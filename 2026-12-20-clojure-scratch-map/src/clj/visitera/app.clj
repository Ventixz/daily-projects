(ns visitera.app
  "Routes, middleware and handlers (chapters 5 and 6).

  The tutorial's routes, by Reitit in Luminus, are:

    GET  /                      the map, for logged-in users
    GET  /login, POST /login    session login (chapter 5)
    GET  /register, POST ...    registration (chapter 5)
    GET  /logout                (POST here: a GET that logs you out can be
                                 triggered by any <img> on any page)
    GET  /api/user-countries    the user's two lists, as EDN (chapter 6)
    PUT  /api/user-countries    {:id \"FR\" :status :visited}, as EDN (chapter 6)

  plus GET /api/countries (names for the country list) and static files."
  (:require [clojure.edn :as edn]
            [clojure.java.io :as io]
            [clojure.string :as str]
            [datomic.client.api :as d]
            [visitera.db :as db]
            [visitera.password :as password]
            [visitera.session :as session]
            [visitera.views :as views])
  (:import (java.io PushbackReader StringReader)
           (java.net URLDecoder)
           (java.nio.charset StandardCharsets)
           (java.security MessageDigest)))

(def cookie-name "visitera")
(def anonymous-ttl-ms (* 30 60 1000))

;; ------------------------------------------------------------ responses

(defn- html [status body]
  {:status status :headers {"Content-Type" "text/html; charset=utf-8"} :body body})

(defn- edn-response [status data]
  {:status status :headers {"Content-Type" "application/edn; charset=utf-8"} :body (pr-str data)})

(defn- redirect [location]
  {:status 303 :headers {"Location" location}})

(defn- text [status s]
  {:status status :headers {"Content-Type" "text/plain; charset=utf-8"} :body (str s "\n")})

(defn- set-cookie [resp {:keys [secure-cookies?]} value max-age-s]
  (update resp :headers assoc "Set-Cookie"
          (str cookie-name "=" value "; Path=/; HttpOnly; SameSite=Lax; Max-Age=" max-age-s
               (when secure-cookies? "; Secure"))))

;; ------------------------------------------------------------ input

(defn parse-form
  "application/x-www-form-urlencoded -> {\"name\" \"value\"}; the first of
  repeated names wins. Throws IllegalArgumentException on a bad %-escape."
  [^String s]
  (if (str/blank? s)
    {}
    (reduce (fn [m pair]
              (let [[k v] (str/split pair #"=" 2)
                    dec #(URLDecoder/decode (or % "") StandardCharsets/UTF_8)
                    k (dec k)]
                (if (or (str/blank? k) (contains? m k)) m (assoc m k (dec v)))))
            {}
            (str/split s #"&"))))

(defn- body-string [req]
  (some-> (:body req) (String. StandardCharsets/UTF_8)))

(defn- content-type? [req t]
  (str/starts-with? (str/lower-case (get-in req [:headers "content-type"] "")) t))

(defn read-edn
  "Exactly one EDN value from `s`, or ::invalid. clojure.edn (unlike
  clojure.core/read-string, which the tutorial uses to load its data file)
  never evaluates anything, and refuses tags it doesn't know, like #=.
  A deeply nested body like [[[[... overflows the reader's stack; that's
  caught here too, so it is a 400 and not a dead request thread."
  [^String s]
  (try
    (let [r (PushbackReader. (StringReader. s))
          v (edn/read {:eof ::invalid} r)]
      (if (and (not= ::invalid v) (= ::eof (edn/read {:eof ::eof} r))) v ::invalid))
    (catch Exception _ ::invalid)
    (catch StackOverflowError _ ::invalid)))

(def ^:private email-re #"^[^\s@]+@[^\s@]+\.[^\s@]+$")

(defn normalize-email [s] (str/lower-case (str/trim (str s))))

(defn validate-registration
  "Chapter 5's checks (the tutorial uses the struct library). Returns a map
  of field -> message, empty when valid."
  [{:strs [email password confirm]}]
  (let [email (normalize-email email)
        pw (str password)]
    (cond-> {}
      (not (re-matches email-re email)) (assoc :email "Enter a valid email address")
      (> (count email) 254)             (assoc :email "That email address is too long")
      (< (count pw) 8)                  (assoc :password "Use at least 8 characters")
      (> (count pw) 128)                (assoc :password "Use at most 128 characters")
      (not= pw (str confirm))           (assoc :confirm "The passwords don't match"))))

(defn- constant-time= [^String a ^String b]
  (and (string? a) (string? b)
       (MessageDigest/isEqual (.getBytes a StandardCharsets/UTF_8) (.getBytes b StandardCharsets/UTF_8))))

;; ------------------------------------------------------------ static files

(def ^:private static-types
  {"css" "text/css; charset=utf-8" "js" "text/javascript; charset=utf-8"
   "json" "application/json" "map" "application/json" "svg" "image/svg+xml" "ico" "image/x-icon"})

(defn static-file
  "Serve resources/public/<path>. Only known extensions, and only paths
  whose every segment starts with a letter, digit, _ or -: that rules out
  '..', '.', hidden files and empty segments in one pattern."
  [uri]
  (let [path (subs uri 1)
        ext (second (re-find #"\.([a-z]+)$" path))]
    (when (and (static-types ext)
               (re-matches #"(?:[A-Za-z0-9_-][A-Za-z0-9_.-]*/)*[A-Za-z0-9_-][A-Za-z0-9_.-]*" path))
      (when-let [res (io/resource (str "public/" path))]
        ;; From a directory, make sure it's a file; from inside the uberjar a
        ;; matching name with an extension can only be a file entry.
        (when (or (not= "file" (.getProtocol res)) (.isFile (io/file res)))
          {:status 200
           :headers {"Content-Type" (static-types ext) "Cache-Control" "no-cache"}
           :body (with-open [in (io/input-stream res)] (.readAllBytes in))})))))

;; ------------------------------------------------------------ handlers

(defn- authed? [req] (some? (get-in req [:session :identity])))

(defn- start-session
  "Log `email` in: always a *new* session id (so an id planted before login,
  session fixation, is worthless afterwards) and a new CSRF token."
  [{:keys [sessions] :as ctx} req email]
  (when-let [old (:session-id req)] (session/delete! sessions old))
  (let [id (session/create! sessions {:identity email})]
    (-> (redirect "/")
        (set-cookie ctx id (quot (:ttl-ms sessions) 1000)))))

(defn- with-anonymous-session
  "Pages with a form need a CSRF token before anyone has logged in, so they
  get a short-lived anonymous session. Calls (page-fn csrf)."
  [{:keys [sessions] :as ctx} req page-fn]
  (if-let [csrf (get-in req [:session :csrf])]
    (page-fn csrf)
    (let [id (session/create! sessions {} anonymous-ttl-ms)
          csrf (:csrf (session/lookup sessions id))]
      (set-cookie (page-fn csrf) ctx id (quot anonymous-ttl-ms 1000)))))

(defn- login-get [ctx req]
  (if (authed? req)
    (redirect "/")
    (with-anonymous-session ctx req #(html 200 (views/login-page {:csrf %})))))

(defn- login-post [{:keys [conn] :as ctx} req]
  (let [{:strs [email password]} (:form req)
        email (normalize-email email)
        csrf (get-in req [:session :csrf])
        again #(html 422 (views/login-page {:csrf csrf :email email :errors %}))]
    (if (or (str/blank? email) (str/blank? password))
      (again {:form "Enter your email and password"})
      (let [user (db/find-user (d/db conn) email)]
        ;; One message for "no such user" and "wrong password", and the same
        ;; amount of hashing for both, so this can't be used to find accounts.
        (if (password/check-or-burn password (:user/password-hash user))
          (start-session ctx req email)
          (again {:form "Wrong email or password"}))))))

(defn- register-get [ctx req]
  (if (authed? req)
    (redirect "/")
    (with-anonymous-session ctx req #(html 200 (views/register-page {:csrf %})))))

(defn- register-post [{:keys [conn] :as ctx} req]
  (let [form (:form req)
        email (normalize-email (get form "email"))
        csrf (get-in req [:session :csrf])
        again #(html 422 (views/register-page {:csrf csrf :email email :errors %}))
        errors (validate-registration form)]
    (if (seq errors)
      (again errors)
      (try
        (db/add-user! conn email (password/derive-hash (get form "password")))
        (start-session ctx req email)
        (catch clojure.lang.ExceptionInfo e
          (if (= ::db/email-taken (:type (ex-data e)))
            (again {:email "That email is already registered"})
            (throw e)))))))

(defn- logout-post [{:keys [sessions] :as ctx} req]
  (when-let [id (:session-id req)] (session/delete! sessions id))
  (set-cookie (redirect "/login") ctx "" 0))

(defn- home [_ req]
  (if (authed? req)
    (-> (html 200 (views/map-page {:csrf (get-in req [:session :csrf])
                                   :email (get-in req [:session :identity])}))
        (assoc-in [:headers "Cache-Control"] "no-store"))
    (redirect "/login")))

(defn- api-countries [{:keys [conn]} _]
  (edn-response 200 (mapv (fn [c] {:id (:country/alpha-2 c) :name (:country/name c)})
                          (db/all-countries (d/db conn)))))

(defn- get-user-countries [{:keys [conn]} req]
  (edn-response 200 (db/get-countries (d/db conn) (get-in req [:session :identity]))))

(defn- put-user-countries [{:keys [conn]} req]
  (if-not (content-type? req "application/edn")
    (edn-response 415 {:error "Send application/edn"})
    (let [v (read-edn (or (body-string req) ""))]
      (if-not (and (map? v) (= #{:id :status} (set (keys v))))
        (edn-response 400 {:error "Expected {:id \"FR\" :status :visited}"})
        (try
          (edn-response 200 (db/set-country-status! conn (get-in req [:session :identity])
                                                    (:id v) (:status v)))
          (catch clojure.lang.ExceptionInfo e
            (if (= ::db/bad-request (:type (ex-data e)))
              (edn-response 400 {:error (ex-message e)})
              (throw e))))))))

;; ------------------------------------------------------------ routing

;; [method path] -> [handler & flags]
;;   :form   parse a urlencoded body into :form
;;   :csrf   require the session's CSRF token (form field or X-CSRF-Token)
;;   :api    require a logged-in session, else 401 (not a redirect: it's XHR)
(def routes
  {[:get "/"]                    [home]
   [:get "/login"]               [login-get]
   [:post "/login"]              [login-post :form :csrf]
   [:get "/register"]            [register-get]
   [:post "/register"]           [register-post :form :csrf]
   [:post "/logout"]             [logout-post :form :csrf]
   [:get "/api/countries"]       [api-countries :api]
   [:get "/api/user-countries"]  [get-user-countries :api]
   [:put "/api/user-countries"]  [put-user-countries :api :csrf]})

(defn- csrf-ok? [req]
  (constant-time= (get-in req [:session :csrf])
                  (or (get-in req [:headers "x-csrf-token"]) (get-in req [:form "csrf"]))))

(defn- dispatch [ctx {:keys [method uri] :as req}]
  (let [method (if (= :head method) :get method)]
    (if-let [[h & flags] (routes [method uri])]
      (let [flags (set flags)
            form? (and (flags :form) (content-type? req "application/x-www-form-urlencoded"))
            req (cond-> req form? (assoc :form (parse-form (or (body-string req) ""))))]
        (cond
          (and (flags :api) (not (authed? req))) (edn-response 401 {:error "Log in first"})
          (and (flags :csrf) (not (csrf-ok? req)))
          (html 403 "<!doctype html><title>Forbidden</title><p>This form has expired. <a href=\"/login\">Start again</a>.</p>")
          :else (h ctx req)))
      (or (when (= :get method) (static-file uri))
          (let [allowed (->> (keys routes) (filter #(= uri (second %))) (map (comp str/upper-case name first)))]
            (if (seq allowed)
              (assoc-in (text 405 "Method Not Allowed") [:headers "Allow"] (str/join ", " (sort allowed)))
              (text 404 "Not Found")))))))

(defn- wrap-session [handler {:keys [sessions]}]
  (fn [req]
    (let [id (get-in req [:cookies cookie-name])
          s (session/lookup sessions id)]
      (handler (cond-> req s (assoc :session s :session-id id))))))

(def security-headers
  {"Content-Security-Policy" (str "default-src 'self'; script-src 'self'; style-src 'self'; "
                                  "img-src 'self' data:; connect-src 'self'; frame-ancestors 'none'; "
                                  "base-uri 'none'; form-action 'self'")
   "X-Content-Type-Options" "nosniff"
   "Referrer-Policy" "same-origin"})

(defn- wrap-errors [handler]
  (fn [req]
    (try
      (update (handler req) :headers #(merge security-headers %))
      (catch IllegalArgumentException _ ;; bad %-escapes in a form body
        (update (text 400 "Bad Request") :headers merge security-headers))
      (catch Exception e
        (.printStackTrace e)
        (update (text 500 "Internal Server Error") :headers merge security-headers)))))

(defn handler
  "The whole app as one Ring-style function. `ctx` is
  {:conn <datomic connection> :sessions <session store> :secure-cookies? bool}."
  [ctx]
  (-> (partial dispatch ctx)
      (wrap-session ctx)
      (wrap-errors)))
