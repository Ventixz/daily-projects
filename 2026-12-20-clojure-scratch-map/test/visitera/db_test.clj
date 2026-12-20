(ns visitera.db-test
  (:require [clojure.test :refer [deftest is testing use-fixtures]]
            [datomic.client.api :as d]
            [visitera.db :as db]
            [visitera.test-util :as tu]))

(def ^:dynamic *conn* nil)

(use-fixtures :each (fn [t] (binding [*conn* (tu/fresh-conn)] (t))))

(deftest migrations-run-once
  (let [conn (tu/fresh-conn {:migrate? false})]
    (is (= [:visitera/schema :visitera/countries] (db/ensure-conforms conn)))
    (is (= [] (db/ensure-conforms conn)) "second run applies nothing")
    (is (= 250 (count (db/all-countries (d/db conn)))))
    (testing "re-seeding by hand doesn't duplicate: countries upsert on alpha-2"
      (d/transact conn {:tx-data (db/read-resource "migrations/countries.edn")})
      (is (= 250 (count (db/all-countries (d/db conn))))))))

(deftest countries-are-seeded
  (let [cs (db/all-countries (d/db *conn*))
        by-a2 (into {} (map (juxt :country/alpha-2 identity)) cs)]
    (is (= {:country/name "Belarus" :country/alpha-2 "BY" :country/alpha-3 "BLR"} (by-a2 "BY")))
    (is (= "Andorra" (:country/name (by-a2 "AD"))))
    (is (= "Kosovo" (:country/name (by-a2 "XK"))))
    (is (= (map :country/name cs) (sort (map :country/name cs))) "sorted by name")))

(deftest users
  (db/add-user! *conn* "a@example.com" "hash-a")
  (is (= "hash-a" (:user/password-hash (db/find-user (d/db *conn*) "a@example.com"))))
  (is (nil? (db/find-user (d/db *conn*) "nobody@example.com")))
  (testing "a second registration for the same email fails and changes nothing"
    (is (= ::db/email-taken
           (try (db/add-user! *conn* "a@example.com" "hash-b")
                (catch clojure.lang.ExceptionInfo e (:type (ex-data e))))))
    (is (= "hash-a" (:user/password-hash (db/find-user (d/db *conn*) "a@example.com"))))))

(deftest racing-registrations-cannot-overwrite-a-password
  ;; With :db.unique/identity (the tutorial's schema) every one of these
  ;; would "succeed" as an upsert and the last hash would win.
  (let [results (tu/race 16 #(try (db/add-user! *conn* "race@example.com" (str "hash-" %))
                                  (str "hash-" %)
                                  (catch clojure.lang.ExceptionInfo _ :taken)))
        winners (remove #{:taken} results)]
    (is (= 1 (count winners)))
    (is (= (first winners)
           (:user/password-hash (db/find-user (d/db *conn*) "race@example.com"))))))

(deftest status-changes
  (db/add-user! *conn* "t@example.com" "h")
  (let [put! #(db/set-country-status! *conn* "t@example.com" %1 %2)]
    (is (= {:visited [] :to-visit []} (db/get-countries (d/db *conn*) "t@example.com")))
    (is (= {:visited ["BY"] :to-visit []} (put! "BY" :visited)))
    (is (= {:visited ["BY"] :to-visit []} (put! "BY" :visited)) "idempotent")
    (is (= {:visited [] :to-visit ["BY"]} (put! "BY" :to-visit)) "moves, never in both")
    (is (= {:visited ["CZ"] :to-visit ["BY"]} (put! "CZ" :visited)))
    (is (= {:visited ["CZ"] :to-visit []} (put! "BY" :not-visited)))
    (is (= {:visited ["CZ"] :to-visit []} (put! "BY" :not-visited)) "removing twice is fine")
    (is (= {:visited ["AD" "CZ" "US"] :to-visit []} (do (put! "US" :visited) (put! "AD" :visited)))
        "sorted, and tiny Andorra works like any other")
    (testing "bad input is refused before touching the database"
      (doseq [[a2 st] [["ZZ" :visited] ["by" :visited] [nil :visited] ["BY" :been] ["BY" "visited"]]]
        (is (= ::db/bad-request
               (try (put! a2 st) (catch clojure.lang.ExceptionInfo e (:type (ex-data e)))))
            (pr-str [a2 st]))))
    (testing "unknown user"
      (is (thrown? clojure.lang.ExceptionInfo
                   (db/set-country-status! *conn* "ghost@example.com" "BY" :visited))))
    (testing "other users are unaffected"
      (db/add-user! *conn* "u@example.com" "h")
      (is (= {:visited [] :to-visit []} (db/get-countries (d/db *conn*) "u@example.com"))))))

(deftest racing-clicks-leave-a-country-in-one-list
  ;; Chapter 6's two-transaction version (remove, then add) lets two of these
  ;; interleave and leave the country in both lists.
  (db/add-user! *conn* "r@example.com" "h")
  (dotimes [_ 5]
    (tu/race 24 #(db/set-country-status! *conn* "r@example.com" "FR"
                                         (if (even? %) :visited :to-visit)))
    (let [{:keys [visited to-visit]} (db/get-countries (d/db *conn*) "r@example.com")]
      (is (= 1 (count (concat visited to-visit))) [visited to-visit]))))
