(ns visitera.password
  "Password hashing with PBKDF2-HMAC-SHA256 from the JDK.

  The tutorial uses buddy.hashers (bcrypt+sha512). Buddy lives on Clojars,
  which this build can't reach, and the JDK already ships PBKDF2. A stored
  hash carries its own algorithm, iteration count and salt:

      pbkdf2-sha256$600000$<salt, base64>$<hash, base64>

  so the iteration count can be raised later without breaking old hashes."
  (:import (java.security MessageDigest SecureRandom)
           (java.util Base64)
           (javax.crypto SecretKeyFactory)
           (javax.crypto.spec PBEKeySpec)))

;; OWASP's 2023 recommendation for PBKDF2-HMAC-SHA256. Tests bind this lower.
(def ^:dynamic *iterations* 600000)

(def ^:private random (SecureRandom.))
(def ^:private b64e (Base64/getEncoder))
(def ^:private b64d (Base64/getDecoder))

(defn- pbkdf2 ^bytes [^String password ^bytes salt iterations]
  (let [spec (PBEKeySpec. (.toCharArray password) salt (int iterations) 256)]
    (try
      (.getEncoded (.generateSecret (SecretKeyFactory/getInstance "PBKDF2WithHmacSHA256") spec))
      (finally (.clearPassword spec)))))

(defn derive-hash
  "Hash a password with a fresh 16-byte salt."
  [^String password]
  (let [salt (byte-array 16)]
    (.nextBytes ^SecureRandom random salt)
    (str "pbkdf2-sha256$" *iterations* "$"
         (.encodeToString b64e salt) "$"
         (.encodeToString b64e (pbkdf2 password salt *iterations*)))))

(defn- parse [^String stored]
  (when (string? stored)
    (let [[alg iters salt hash :as parts] (.split stored "\\$" -1)]
      (when (and (= 4 (count parts)) (= "pbkdf2-sha256" alg))
        (try
          (let [n (Long/parseLong iters)]
            (when (<= 1 n 10000000)
              {:iterations n :salt (.decode b64d ^String salt) :hash (.decode b64d ^String hash)}))
          (catch IllegalArgumentException _ nil))))))

(defn check
  "True when `password` matches `stored`. A malformed stored value is
  simply a mismatch. The comparison is constant-time."
  [^String password stored]
  (boolean
   (when-let [{:keys [iterations salt hash]} (parse stored)]
     (MessageDigest/isEqual ^bytes hash (pbkdf2 password salt iterations)))))

;; Checked against when the email is unknown, so a login for an unknown
;; email costs the same as one with a wrong password and response time does
;; not reveal which emails have accounts.
(def ^:private dummy (delay (derive-hash "not a real password")))

(defn check-or-burn
  "Like `check`, but with a nil `stored` (no such user) it still does the
  full key derivation against a dummy hash, and returns false."
  [password stored]
  (if (some? stored)
    (check password stored)
    (do (check password @dummy) false)))
