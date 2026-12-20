(ns visitera.test-util
  (:require [visitera.db :as db])
  (:import (java.util.concurrent CountDownLatch)))

(defn fresh-conn
  "A new, empty in-memory database (migrated unless :migrate? false)."
  ([] (fresh-conn {}))
  ([{:keys [migrate?] :or {migrate? true}}]
   (let [conn (db/connect {:storage-dir :mem
                           :system (str "test-" (random-uuid))
                           :db-name "visitera"})]
     (when migrate? (db/ensure-conforms conn))
     conn)))

(defn race
  "Run (f i) for i in 0..n-1 on n threads released at the same moment;
  returns the results in order. Exceptions are returned, not thrown."
  [n f]
  (let [go (CountDownLatch. 1)
        futs (mapv (fn [i] (future (.await go) (try (f i) (catch Throwable t t)))) (range n))]
    (.countDown go)
    (mapv deref futs)))
