(ns visitera.app-test
  "The handler as a function of maps: a fake browser keeps a cookie jar."
  (:require [clojure.edn :as edn]
            [clojure.string :as str]
            [clojure.test :refer [deftest is testing use-fixtures]]
            [visitera.app :as app]
            [visitera.password :as password]
            [visitera.session :as session]
            [visitera.test-util :as tu])
  (:import (java.net URLEncoder)
           (java.nio.charset StandardCharsets)))

(def ^:dynamic *ctx* nil)
(def ^:dynamic *h* nil)

(use-fixtures :each
  (fn [t]
    (binding [password/*iterations* 1000]
      (let [ctx {:conn (tu/fresh-conn) :sessions (session/store {})}]
        (binding [*ctx* ctx *h* (app/handler ctx)] (t))))))

;; ---------------------------------------------------------------- fake browser

(defn browser [] (atom {}))

(defn- form-body [m]
  (str/join "&" (for [[k v] m] (str (URLEncoder/encode (name k) StandardCharsets/UTF_8) "="
                                    (URLEncoder/encode (str v) StandardCharsets/UTF_8)))))

(defn request!
  [b method uri & [{:keys [headers body]}]]
  (let [resp (*h* {:method method :uri uri :headers (or headers {})
                   :cookies @b
                   :body (some-> body (.getBytes StandardCharsets/UTF_8))})]
    (when-let [c (get-in resp [:headers "Set-Cookie"])]
      (let [[_ v] (re-find #"^visitera=([^;]*)" c)]
        (if (or (str/blank? v) (str/includes? c "Max-Age=0"))
          (swap! b dissoc "visitera")
          (swap! b assoc "visitera" v))))
    resp))

(defn csrf-of [resp] (second (re-find #"name=\"csrf\" value=\"([^\"]+)\"" (str (:body resp)))))

(defn post-form! [b uri m]
  (request! b :post uri {:headers {"content-type" "application/x-www-form-urlencoded"}
                         :body (form-body m)}))

(defn register! [b email pw]
  (let [token (csrf-of (request! b :get "/register"))]
    (post-form! b "/register" {:email email :password pw :confirm pw :csrf token})))

(defn login! [b email pw]
  (let [token (csrf-of (request! b :get "/login"))]
    (post-form! b "/login" {:email email :password pw :csrf token})))

(defn page-csrf [b] (csrf-of (request! b :get "/")))

(defn put-edn! [b data & [{:keys [csrf content-type raw]}]]
  (request! b :put "/api/user-countries"
            {:headers {"content-type" (or content-type "application/edn")
                       "x-csrf-token" (or csrf (page-csrf b))}
             :body (or raw (pr-str data))}))

(defn edn-body [resp] (edn/read-string (:body resp)))

;; ---------------------------------------------------------------- tests

(deftest pages-need-login
  (let [b (browser)]
    (is (= {:status 303 :location "/login"}
           (let [r (request! b :get "/")] {:status (:status r) :location (get-in r [:headers "Location"])})))
    (is (= 401 (:status (request! b :get "/api/user-countries"))))
    (is (= 401 (:status (request! b :get "/api/countries"))))
    (is (= 401 (:status (put-edn! b {:id "FR" :status :visited} {:csrf "x"}))))))

(deftest register-login-logout
  (let [b (browser)
        r (register! b "Ann@Example.com " "correct horse")]
    (is (= 303 (:status r)))
    (is (= "/" (get-in r [:headers "Location"])))
    (testing "registration logs you in, with the email normalised"
      (let [home (request! b :get "/")]
        (is (= 200 (:status home)))
        (is (str/includes? (:body home) "ann@example.com"))
        (is (= "no-store" (get-in home [:headers "Cache-Control"])))))
    (testing "logout ends the session on the server, not just in the browser"
      (let [stolen @b]
        (is (= 303 (:status (post-form! b "/logout" {:csrf (page-csrf b)}))))
        (is (nil? (get @b "visitera")))
        (is (= 401 (:status (*h* {:method :get :uri "/api/user-countries" :headers {} :cookies stolen}))))))
    (testing "log back in, with the email typed differently"
      (is (= 303 (:status (login! b " ANN@example.com" "correct horse"))))
      (is (= 200 (:status (request! b :get "/")))))))

(deftest login-failures-look-the-same
  (register! (browser) "bob@example.com" "s3cret-pass")
  (let [wrong (login! (browser) "bob@example.com" "nope-nope")
        nobody (login! (browser) "nobody@example.com" "nope-nope")]
    (is (= 422 (:status wrong) (:status nobody)))
    (is (str/includes? (:body wrong) "Wrong email or password"))
    (is (= (str/replace (:body wrong) #"(?:value|content)=\"[^\"]*\"" "")
           (str/replace (:body nobody) #"(?:value|content)=\"[^\"]*\"" ""))
        "same page apart from the echoed email and the token")))

(deftest registration-validation
  (let [b (browser)
        token (csrf-of (request! b :get "/register"))
        try! #(post-form! b "/register" (assoc % :csrf token))]
    (is (str/includes? (:body (try! {:email "not-an-email" :password "longenough" :confirm "longenough"}))
                       "valid email"))
    (is (str/includes? (:body (try! {:email "a@b.co" :password "short" :confirm "short"})) "at least 8"))
    (is (str/includes? (:body (try! {:email "a@b.co" :password "longenough" :confirm "different"})) "match"))
    (testing "the echoed email is escaped"
      (let [body (:body (try! {:email "<script>@x.io" :password "x" :confirm "y"}))]
        (is (not (str/includes? body "<script>")))
        (is (str/includes? body "&lt;script&gt;@x.io"))))
    (testing "duplicate email, in any case"
      (is (= 303 (:status (register! (browser) "dup@example.com" "longenough"))))
      (is (str/includes? (:body (register! (browser) "DUP@example.com" "longenough"))
                         "already registered")))))

(deftest csrf-is-required
  (let [b (browser)]
    (testing "login form without a token or with another session's token"
      (request! b :get "/login")
      (is (= 403 (:status (post-form! b "/login" {:email "a@b.co" :password "x"}))))
      (let [other (csrf-of (request! (browser) :get "/login"))]
        (is (= 403 (:status (post-form! b "/login" {:email "a@b.co" :password "x" :csrf other}))))))
    (testing "no session at all"
      (is (= 403 (:status (post-form! (browser) "/register" {:email "a@b.co" :csrf "anything"})))))
    (register! b "c@example.com" "longenough")
    (testing "API PUT needs the header"
      (is (= 403 (:status (put-edn! b {:id "FR" :status :visited} {:csrf "forged"}))))
      (is (= 200 (:status (put-edn! b {:id "FR" :status :visited})))))
    (testing "logout needs it too: a cross-site form can't log you out"
      (is (= 403 (:status (post-form! b "/logout" {}))))
      (is (= 200 (:status (request! b :get "/")))))))

(deftest login-rotates-the-session-id
  ;; Session fixation: an attacker who planted a session id in your browser
  ;; before you logged in must not share your logged-in session.
  (register! (browser) "fix@example.com" "longenough")
  (let [b (browser)
        _ (request! b :get "/login")
        planted @b]
    (login! b "fix@example.com" "longenough")
    (is (not= (get planted "visitera") (get @b "visitera")))
    (is (= 401 (:status (*h* {:method :get :uri "/api/user-countries" :headers {} :cookies planted}))))))

(deftest countries-api
  (let [b (browser)]
    (register! b "map@example.com" "longenough")
    (is (= {:visited [] :to-visit []} (edn-body (request! b :get "/api/user-countries"))))
    (is (= {:visited ["FR"] :to-visit []} (edn-body (put-edn! b {:id "FR" :status :visited}))))
    (is (= {:visited [] :to-visit ["FR"]} (edn-body (put-edn! b {:id "FR" :status :to-visit}))))
    (is (= {:visited [] :to-visit ["FR"]} (edn-body (request! b :get "/api/user-countries"))))
    (let [cs (edn-body (request! b :get "/api/countries"))]
      (is (= 250 (count cs)))
      (is (some #{{:id "AD" :name "Andorra"}} cs)))
    (testing "another user sees only their own lists"
      (let [b2 (browser)]
        (register! b2 "other@example.com" "longenough")
        (is (= {:visited [] :to-visit []} (edn-body (request! b2 :get "/api/user-countries"))))))))

(defn- are-statuses [b status]
  (doseq [[expect opts] [[400 {:raw "{:id \"ZZ\" :status :visited}"}]
                         [400 {:raw "{:id \"FR\" :status :been}"}]
                         [400 {:raw "{:id \"FR\" :status \"visited\"}"}]
                         [400 {:raw "{:id \"FR\"}"}]
                         [400 {:raw "{:id \"FR\" :status :visited :admin true}"}]
                         [400 {:raw "[\"FR\" :visited]"}]
                         [400 {:raw "{:id \"FR\" :status :visited} {:extra 1}"}]
                         [400 {:raw "{:id \"FR\""}]
                         [400 {:raw ""}]
                         [400 {:raw "#=(java.lang.System/exit 1)"}]
                         [400 {:raw "#inst \"not a date\""}]
                         [400 {:raw (str (apply str (repeat 60000 "[")) (apply str (repeat 60000 "]")))}]
                         [415 {:raw "{:id \"FR\" :status :visited}" :content-type "application/json"}]]]
    (is (= expect (status opts)) (subs (:raw opts) 0 (min 40 (count (:raw opts))))))
  (is (= {:visited [] :to-visit []} (edn-body (request! b :get "/api/user-countries")))
      "nothing was changed"))

(deftest countries-api-rejects-bad-input
  (let [b (browser)
        _ (register! b "bad@example.com" "longenough")
        status #(:status (put-edn! b nil %))]
    (are-statuses b status)))

(deftest routing-and-static-files
  (let [b (browser)]
    (is (= 404 (:status (request! b :get "/nope"))))
    (let [r (request! b :delete "/login")]
      (is (= 405 (:status r)))
      (is (= "GET, POST" (get-in r [:headers "Allow"]))))
    (let [r (request! b :get "/world.json")]
      (is (= 200 (:status r)))
      (is (= "application/json" (get-in r [:headers "Content-Type"]))))
    (is (= 200 (:status (request! b :get "/css/app.css"))))
    ;; test-resources/secret.json and test-resources/public/.hidden.css exist,
    ;; so these would be served if the path check let them through: the class
    ;; loader resolves public/../secret.json to the classpath root.
    (doseq [uri ["/../secret.json" "/css/../../secret.json" "/./../secret.json" "/.hidden.css"
                 "/../project.clj" "/css/../../project.clj" "/%2e%2e/project.clj"
                 "/migrations/schema.edn" "/public/world.json" "/css" "/css/"]]
      (is (= 404 (:status (request! b :get uri))) uri))
    (testing "security headers on every response"
      (doseq [r [(request! b :get "/login") (request! b :get "/nope") (request! b :get "/world.json")]]
        (is (str/includes? (get-in r [:headers "Content-Security-Policy"]) "frame-ancestors 'none'"))
        (is (= "nosniff" (get-in r [:headers "X-Content-Type-Options"])))))
    (testing "a malformed form body is a 400, not a 500"
      (request! b :get "/login")
      (is (= 400 (:status (request! b :post "/login" {:headers {"content-type" "application/x-www-form-urlencoded"}
                                                       :body "email=%zz"})))))))

(deftest cookie-flags
  (let [set-cookie #(get-in % [:headers "Set-Cookie"])
        plain (set-cookie (request! (browser) :get "/login"))
        secure (set-cookie ((app/handler (assoc *ctx* :secure-cookies? true))
                            {:method :get :uri "/login" :headers {} :cookies {}}))]
    (is (str/includes? plain "HttpOnly"))
    (is (str/includes? plain "SameSite=Lax"))
    (is (not (str/includes? plain "Secure")))
    (is (str/includes? secure "; Secure"))))

(deftest anonymous-sessions-are-short-lived
  (let [now (atom 0)
        ctx (assoc *ctx* :sessions (session/store {:clock #(deref now)}))
        h (app/handler ctx)
        r (h {:method :get :uri "/login" :headers {} :cookies {}})
        id (second (re-find #"visitera=([^;]+)" (get-in r [:headers "Set-Cookie"])))]
    (is (some? (session/lookup (:sessions ctx) id)))
    (reset! now (inc app/anonymous-ttl-ms))
    (is (nil? (session/lookup (:sessions ctx) id)))))
