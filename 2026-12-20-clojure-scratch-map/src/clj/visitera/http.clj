(ns visitera.http
  "A Ring-shaped adapter over the JDK's built-in HTTP server.

  Luminus gives the tutorial Ring + Jetty. Ring is on Clojars, so this is the
  small part of Ring the app needs: a request becomes a map, a handler
  returns a map, and the adapter writes it out. Handlers stay plain
  functions of maps and are tested without a socket.

  Request:  {:method :get :uri \"/\" :query-string .. :headers {\"lower-case\" \"value\"}
             :cookies {\"name\" \"value\"} :body <bytes or nil>}
  Response: {:status 200 :headers {\"Name\" \"value\" or [\"v1\" \"v2\"]} :body <string, bytes or nil>}"
  (:require [clojure.string :as str])
  (:import (com.sun.net.httpserver HttpExchange HttpHandler HttpServer)
           (java.io ByteArrayOutputStream InputStream)
           (java.net InetSocketAddress)
           (java.nio.charset StandardCharsets)
           (java.util.concurrent Executors)))

(def max-body-bytes (* 64 1024))

(defn parse-cookies
  "Cookie header -> map. A malformed pair is skipped; the first of two
  same-named cookies wins (browsers send the most specific path first)."
  [header]
  (if (str/blank? header)
    {}
    (reduce (fn [m pair]
              (let [[k v] (str/split (str/trim pair) #"=" 2)]
                (if (and v (not (str/blank? k)) (not (contains? m k))) (assoc m k v) m)))
            {}
            (str/split header #";"))))

(defn- read-body
  "Up to `limit` bytes of the body, or ::too-large. Reads at most limit + 1
  bytes, so a client can't make the server buffer more than that."
  [^InputStream in limit]
  (let [out (ByteArrayOutputStream.)
        buf (byte-array 8192)]
    (loop [total 0]
      (let [n (.read in buf 0 (int (min (alength buf) (- (inc limit) total))))]
        (cond
          (neg? n) (.toByteArray out)
          (> (+ total n) limit) ::too-large
          :else (do (.write out buf 0 n) (recur (+ total n))))))))

(defn- request [^HttpExchange ex]
  (let [h (.getRequestHeaders ex)
        headers (into {} (for [[k vs] h :when (seq vs)] [(str/lower-case k) (first vs)]))
        uri (.getRequestURI ex)
        declared (some-> (get headers "content-length") parse-long)]
    {:method       (keyword (str/lower-case (.getRequestMethod ex)))
     :uri          (.getRawPath uri)
     :query-string (.getRawQuery uri)
     :headers      headers
     :cookies      (parse-cookies (get headers "cookie"))
     :remote-addr  (some-> (.getRemoteAddress ex) .getAddress .getHostAddress)
     :body         (if (and declared (> declared max-body-bytes))
                     ::too-large
                     (let [b (read-body (.getRequestBody ex) max-body-bytes)]
                       (if (and (bytes? b) (zero? (alength ^bytes b))) nil b)))}))

(defn- ->bytes ^bytes [body]
  (cond (nil? body) (byte-array 0)
        (bytes? body) body
        :else (.getBytes (str body) StandardCharsets/UTF_8)))

(defn- respond [^HttpExchange ex {:keys [status headers body]}]
  (let [bs (->bytes body)
        rh (.getResponseHeaders ex)]
    (doseq [[k v] headers, v (if (sequential? v) v [v])]
      (.add rh (name k) (str v)))
    ;; -1 means "no body" to HttpExchange; HEAD and 204/304 must not have one.
    (let [no-body? (or (= "HEAD" (.getRequestMethod ex)) (#{204 304} status) (zero? (alength bs)))]
      (.sendResponseHeaders ex (int status) (if no-body? -1 (alength bs)))
      (when-not no-body?
        (with-open [os (.getResponseBody ex)] (.write os bs))))))

(defn too-large [] {:status 413 :headers {"Content-Type" "text/plain; charset=utf-8"} :body "Request body too large\n"})

(defn start!
  "Serve `handler` on `port` (0 picks a free one). Each request runs on its
  own virtual thread. Returns {:server .. :port ..}."
  [handler {:keys [port host] :or {port 3000 host "127.0.0.1"}}]
  (let [server (HttpServer/create (InetSocketAddress. ^String host (int port)) 0)]
    (.createContext server "/"
                    (reify HttpHandler
                      (handle [_ ex]
                        (try
                          (let [req (request ex)]
                            (respond ex (if (= ::too-large (:body req)) (too-large) (handler req))))
                          (catch Throwable t
                            (.printStackTrace t)
                            (try (respond ex {:status 500 :body "Internal Server Error\n"})
                                 (catch Throwable _ nil)))
                          (finally (.close ex))))))
    (.setExecutor server (Executors/newVirtualThreadPerTaskExecutor))
    (.start server)
    {:server server :port (.getPort (.getAddress server))}))

(defn stop! [{:keys [^HttpServer server]}]
  (.stop server 0))
