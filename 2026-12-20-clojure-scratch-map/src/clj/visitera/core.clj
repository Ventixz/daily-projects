(ns visitera.core
  "Entry point: `lein run` (chapter 3). Settings come from the environment:

    PORT                   default 3000
    HOST                   default 127.0.0.1 (0.0.0.0 in a container)
    VISITERA_DATA          directory for the Datomic Local database, default ./var
    VISITERA_SECURE_COOKIE true when served over HTTPS (adds Secure to the cookie)"
  (:require [clojure.java.io :as io]
            [visitera.app :as app]
            [visitera.db :as db]
            [visitera.http :as http]
            [visitera.session :as session])
  (:gen-class))

(defn start
  "Connect, migrate and serve. Returns a map for `stop`."
  [{:keys [port host storage-dir secure-cookies?] :or {port 3000 host "127.0.0.1"}}]
  (let [conn (db/connect {:storage-dir storage-dir})
        applied (db/ensure-conforms conn)
        ctx {:conn conn :sessions (session/store {}) :secure-cookies? secure-cookies?}
        server (http/start! (app/handler ctx) {:port port :host host})]
    (when (seq applied) (println "applied migrations:" applied))
    (assoc ctx :server server :port (:port server))))

(defn stop [{:keys [server]}] (http/stop! server))

(defn -main [& _]
  (let [env #(System/getenv %)
        dir (.getCanonicalPath (io/file (or (env "VISITERA_DATA") "var")))
        _ (.mkdirs (io/file dir))
        sys (start {:port (or (some-> (env "PORT") parse-long) 3000)
                    :host (or (env "HOST") "127.0.0.1")
                    :storage-dir dir
                    :secure-cookies? (= "true" (env "VISITERA_SECURE_COOKIE"))})]
    (println (str "Visitera on http://localhost:" (:port sys) "/  (data in " dir ")"))
    (.addShutdownHook (Runtime/getRuntime) (Thread. #(stop sys)))
    @(promise)))
