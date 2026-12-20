(ns visitera.db
  "Everything that talks to Datomic (chapters 4 and 6).

  The tutorial uses the Datomic Free peer library with a separate
  transactor process. Datomic Free is gone; this uses Datomic Local, which
  is on Maven Central, runs in-process, keeps data in a directory (or only
  in memory, for tests) and speaks the Client API. The queries are the same
  Datalog; the differences are that `transact` and `q` take maps, there is
  no `d/entity`/`d/touch`, and `pull` does that job."
  (:require [clojure.edn :as edn]
            [clojure.java.io :as io]
            [datomic.client.api :as d]))

;; ---------------------------------------------------------------- connect

(defn connect
  "Connect to (creating if needed) a database. `storage-dir` is :mem for an
  in-memory database or an absolute directory path."
  [{:keys [storage-dir system db-name] :or {system "visitera" db-name "visitera"}}]
  (let [client (d/client {:server-type :datomic-local
                          :storage-dir storage-dir
                          :system system})]
    (d/create-database client {:db-name db-name})
    (d/connect client {:db-name db-name})))

;; ---------------------------------------------------------------- migrations
;;
;; The tutorial installs its .edn files with the `conformity` library, which
;; records which "norms" a database already has so that each runs once.
;; This is that idea in a few lines: a norm name is stored in the same
;; transaction as the norm's data, so a norm is either fully applied and
;; recorded, or neither.

(def norms
  [[:visitera/schema    "migrations/schema.edn"]
   [:visitera/countries "migrations/countries.edn"]])

(def ^:private norm-attr
  [{:db/ident       :visitera.norm/name
    :db/valueType   :db.type/keyword
    :db/cardinality :db.cardinality/one
    :db/unique      :db.unique/identity}])

(defn read-resource [path]
  (edn/read-string (slurp (or (io/resource path)
                              (throw (ex-info "missing resource" {:path path}))))))

(defn conformed? [db norm]
  (some? (:db/id (d/pull db [:db/id] [:visitera.norm/name norm]))))

(defn ensure-conforms
  "Apply every norm the database doesn't have yet. Returns the names of the
  norms applied this time. Safe to call on every start."
  [conn]
  (d/transact conn {:tx-data norm-attr})
  (vec (for [[norm path] norms
             :when (not (conformed? (d/db conn) norm))]
         (do (d/transact conn {:tx-data (conj (vec (read-resource path))
                                              {:visitera.norm/name norm})})
             norm))))

;; ---------------------------------------------------------------- users

(defn find-user
  "{:db/id .. :user/email .. :user/password-hash ..} or nil."
  [db email]
  (let [u (d/pull db [:db/id :user/email :user/password-hash] [:user/email email])]
    (when (:user/email u) u)))

(defn- unique-conflict? [e]
  (loop [e e]
    (cond (nil? e) false
          (= :db.error/unique-conflict (:db/error (ex-data e))) true
          :else (recur (.getCause ^Throwable e)))))

(defn add-user!
  "Create a user. Throws ex-info with {:type ::email-taken} when the email is
  already registered, including when two registrations race."
  [conn email password-hash]
  (try
    (d/transact conn {:tx-data [{:user/email email :user/password-hash password-hash}]})
    nil
    (catch Exception e
      (if (unique-conflict? e)
        (throw (ex-info "email taken" {:type ::email-taken :email email}))
        (throw e)))))

;; ---------------------------------------------------------------- countries

(defn all-countries
  "Every country, sorted by name: [{:country/name .. :country/alpha-2 ..}]."
  [db]
  (->> (d/q '[:find (pull ?c [:country/name :country/alpha-2 :country/alpha-3])
              :where [?c :country/alpha-2]]
            db)
       (map first)
       (sort-by :country/name)
       vec))

(defn country-exists? [db alpha-2]
  (and (string? alpha-2)
       (some? (:db/id (d/pull db [:db/id] [:country/alpha-2 alpha-2])))))

(defn get-countries
  "The user's lists as sorted vectors of alpha-2 codes:
  {:visited [\"CZ\" \"US\"] :to-visit [\"FR\"]}. Same shape as chapter 6's
  format-countries, minus the (first (first ...)) unwrapping: a pull with a
  lookup ref returns the map directly."
  [db email]
  (let [u (d/pull db [{:user/countries-visited [:country/alpha-2]}
                      {:user/countries-to-visit [:country/alpha-2]}]
                  [:user/email email])
        codes #(->> (get u %) (map :country/alpha-2) sort vec)]
    {:visited  (codes :user/countries-visited)
     :to-visit (codes :user/countries-to-visit)}))

(def statuses #{:visited :to-visit :not-visited})

(def ^:private attr {:visited :user/countries-visited
                     :to-visit :user/countries-to-visit})

(defn status-tx
  "Transaction data that puts a country into exactly one state.

  Chapter 6 does this as two transactions, first remove the country from
  both lists and then add it to one. Between the two another request can
  run, and two quick clicks can leave a country in *both* lists. Here it is
  one transaction: retract from the other list, assert into this one.
  Retracting a fact that isn't there is a no-op in Datomic, so no read is
  needed first. (Retracting from *this* list too would conflict with the
  assertion in the same transaction, so that one is left alone; asserting a
  fact that already holds is also a no-op.)"
  [email alpha-2 status]
  (let [user [:user/email email]
        country [:country/alpha-2 alpha-2]
        retract (fn [a] [:db/retract user a country])]
    (case status
      :visited     [(retract :user/countries-to-visit) [:db/add user :user/countries-visited country]]
      :to-visit    [(retract :user/countries-visited) [:db/add user :user/countries-to-visit country]]
      :not-visited [(retract :user/countries-visited) (retract :user/countries-to-visit)])))

(defn set-country-status!
  "Set a country's status for a user and return the user's lists after the
  change. Throws ex-info {:type ::bad-request} for an unknown status, country
  or user."
  [conn email alpha-2 status]
  (when-not (statuses status)
    (throw (ex-info "unknown status" {:type ::bad-request :status status})))
  (let [db (d/db conn)]
    ;; Countries are only ever added by migrations, and users are never
    ;; deleted, so checking first and transacting after can't race.
    (when-not (country-exists? db alpha-2)
      (throw (ex-info "unknown country" {:type ::bad-request :country alpha-2})))
    (when-not (find-user db email)
      (throw (ex-info "unknown user" {:type ::bad-request}))))
  (let [{:keys [db-after]} (d/transact conn {:tx-data (status-tx email alpha-2 status)})]
    (get-countries db-after email)))
