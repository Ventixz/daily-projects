(ns visitera.session
  "An in-memory session store, as in the tutorial (Luminus's
  ttl-memory-store, which chapter 6 stretches to three days).

  A session is a map like {:identity \"a@b.c\" :csrf \"...\"}. The cookie
  holds only a random id; everything else stays on the server, so logging
  out really ends the session (deleting the entry) instead of trusting the
  browser to forget a cookie. Sessions are lost on restart, which is the
  trade-off the tutorial makes too."
  (:import (java.security SecureRandom)
           (java.util Base64)))

(def ^:private random (SecureRandom.))

(defn random-token
  "32 random bytes, URL-safe base64. Used for session ids and CSRF tokens."
  []
  (let [b (byte-array 32)]
    (.nextBytes ^SecureRandom random b)
    (.encodeToString (.withoutPadding (Base64/getUrlEncoder)) b)))

(defn store
  "A new store. `ttl-ms` is the absolute lifetime of a session; `clock` is a
  0-arg fn returning epoch millis (tests pass a fake one)."
  [{:keys [ttl-ms clock] :or {ttl-ms (* 3 24 60 60 1000) clock #(System/currentTimeMillis)}}]
  {:sessions (atom {}) :ttl-ms ttl-ms :clock clock})

(defn- sweep
  "Drop expired sessions, so abandoned ones don't pile up in memory."
  [m now]
  (into {} (remove (fn [[_ s]] (<= (::expires s) now))) m))

(defn create!
  "Store `data` under a fresh id (with a fresh CSRF token unless one is
  given) and return the id. `ttl-ms` overrides the store's lifetime: the
  anonymous sessions that only carry a CSRF token for the login form get a
  short one, so a flood of GET /login can't hold memory for three days."
  ([store data] (create! store data nil))
  ([{:keys [sessions clock] :as store} data ttl-ms]
   (let [id (random-token)
         now (clock)
         ttl (or ttl-ms (:ttl-ms store))]
     (swap! sessions #(-> (if (zero? (rem (count %) 64)) (sweep % now) %)
                          (assoc id (merge {:csrf (random-token)} data {::expires (+ now ttl)}))))
     id)))

(defn lookup
  "The session for `id`, or nil when there is none or it has expired."
  [{:keys [sessions clock]} id]
  (when (string? id)
    (when-let [s (get @sessions id)]
      (if (< (clock) (::expires s))
        (dissoc s ::expires)
        (do (swap! sessions dissoc id) nil)))))

(defn delete! [{:keys [sessions]} id]
  (swap! sessions dissoc id)
  nil)

(defn size [{:keys [sessions]}] (count @sessions))
