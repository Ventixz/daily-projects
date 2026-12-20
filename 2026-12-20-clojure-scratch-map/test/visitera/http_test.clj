(ns visitera.http-test
  "The adapter over a real socket, and the whole app through it."
  (:require [clojure.string :as str]
            [clojure.test :refer [deftest is testing]]
            [visitera.core :as core]
            [visitera.http :as http]
            [visitera.password :as password])
  (:import (java.io BufferedReader InputStreamReader)
           (java.net Socket)
           (java.net.http HttpClient HttpClient$Redirect HttpRequest HttpRequest$BodyPublishers HttpResponse$BodyHandlers)
           (java.net URI)
           (java.nio.charset StandardCharsets)))

(defn- raw
  "Send raw bytes, return the status line and headers."
  [port ^String req]
  (with-open [s (Socket. "127.0.0.1" (int port))]
    (.setSoTimeout s 5000)
    (let [out (.getOutputStream s)]
      (.write out (.getBytes req StandardCharsets/ISO_8859_1))
      (.flush out)
      (let [r (BufferedReader. (InputStreamReader. (.getInputStream s) StandardCharsets/ISO_8859_1))]
        (str/join "\n" (take-while (complement str/blank?) (repeatedly #(.readLine r))))))))

(deftest adapter
  (let [seen (atom nil)
        srv (http/start! (fn [req] (reset! seen req)
                           {:status 200 :headers {"X-Two" ["a" "b"]} :body "héllo"})
                         {:port 0})
        port (:port srv)]
    (try
      (testing "request map"
        (raw port "POST /p/a%20th?x=1 HTTP/1.1\r\nHost: x\r\nCookie: a=1; b=2=3; a=9; junk\r\nContent-Length: 3\r\nX-Up: Yes\r\nConnection: close\r\n\r\nabc")
        (is (= :post (:method @seen)))
        (is (= "/p/a%20th" (:uri @seen)) "raw path: no decoding before routing")
        (is (= "x=1" (:query-string @seen)))
        (is (= {"a" "1" "b" "2=3"} (:cookies @seen)) "first wins, values may hold =")
        (is (= "Yes" (get-in @seen [:headers "x-up"])))
        (is (= "abc" (String. ^bytes (:body @seen) StandardCharsets/UTF_8))))
      (testing "response: UTF-8 length, repeated headers"
        (let [head (raw port "GET / HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n")]
          (is (str/includes? head "Content-length: 6"))
          (is (= 2 (count (re-seq #"(?i)x-two:" head))))))
      (testing "HEAD has headers but no body"
        (is (str/starts-with? (raw port "HEAD / HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n") "HTTP/1.1 200")))
      (testing "bodies over the limit: refused by Content-Length before reading"
        (reset! seen nil)
        (let [head (raw port (str "PUT / HTTP/1.1\r\nHost: x\r\nConnection: close\r\nContent-Length: "
                                  (inc http/max-body-bytes) "\r\n\r\n"))]
          (is (str/starts-with? head "HTTP/1.1 413"))
          (is (nil? @seen) "the handler never ran")))
      (testing "...and by counting when the length isn't declared (chunked)"
        (let [chunk (apply str (repeat 1000 "a"))
              body (str (apply str (repeat 70 (str "3e8\r\n" chunk "\r\n"))) "0\r\n\r\n")
              head (raw port (str "PUT / HTTP/1.1\r\nHost: x\r\nConnection: close\r\nTransfer-Encoding: chunked\r\n\r\n" body))]
          (is (str/starts-with? head "HTTP/1.1 413"))))
      (finally (http/stop! srv)))))

(deftest handler-exceptions-are-500s
  (let [srv (http/start! (fn [_] (throw (RuntimeException. "boom"))) {:port 0})]
    (try
      (is (str/starts-with? (raw (:port srv) "GET / HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n") "HTTP/1.1 500"))
      (finally (http/stop! srv)))))

(deftest whole-app-over-http
  (binding [password/*iterations* 1000]
    (let [sys (core/start {:port 0 :storage-dir :mem})
          base (str "http://127.0.0.1:" (:port sys))
          client (-> (HttpClient/newBuilder) (.followRedirects HttpClient$Redirect/NEVER) .build)
          jar (atom nil)
          send (fn [^java.net.http.HttpRequest$Builder b]
                 (let [r (.send client (.build (cond-> b @jar (.header "Cookie" @jar)))
                                (HttpResponse$BodyHandlers/ofString))]
                   (when-let [c (.orElse (.firstValue (.headers r) "set-cookie") nil)]
                     (reset! jar (first (str/split c #";"))))
                   r))
          get* #(send (HttpRequest/newBuilder (URI. (str base %))))
          csrf #(second (re-find #"name=\"csrf\" value=\"([^\"]+)\"" (.body %)))
          form (fn [path body]
                 (send (-> (HttpRequest/newBuilder (URI. (str base path)))
                           (.header "Content-Type" "application/x-www-form-urlencoded")
                           (.POST (HttpRequest$BodyPublishers/ofString body)))))]
      (try
        (let [token (csrf (get* "/register"))
              r (form "/register" (str "email=net%40example.com&password=longenough&confirm=longenough&csrf=" token))]
          (is (= 303 (.statusCode r)))
          (let [page (get* "/")
                token (second (re-find #"name=\"csrf-token\" content=\"([^\"]+)\"" (.body page)))
                put (send (-> (HttpRequest/newBuilder (URI. (str base "/api/user-countries")))
                              (.header "Content-Type" "application/edn")
                              (.header "X-CSRF-Token" token)
                              (.PUT (HttpRequest$BodyPublishers/ofString "{:id \"JP\" :status :to-visit}"))))]
            (is (= 200 (.statusCode page)))
            (is (str/includes? (.body page) "My map · Visitera") "UTF-8 survives the round trip")
            (is (= "{:visited [], :to-visit [\"JP\"]}" (.body put)))
            ;; resources/public/js/app.js is build output (lein build-cljs), not
            ;; committed; when it has been built, it must be served.
            (when (clojure.java.io/resource "public/js/app.js")
              (is (= 200 (.statusCode (get* "/js/app.js"))) "the compiled client is served"))))
        (finally (core/stop sys))))))
