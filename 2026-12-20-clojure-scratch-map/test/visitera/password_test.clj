(ns visitera.password-test
  (:require [clojure.string :as str]
            [clojure.test :refer [deftest is testing]]
            [visitera.password :as pw]))

(deftest hashing
  (binding [pw/*iterations* 1000]
    (let [h (pw/derive-hash "correct horse")]
      (is (str/starts-with? h "pbkdf2-sha256$1000$"))
      (is (pw/check "correct horse" h))
      (is (not (pw/check "correct horsE" h)))
      (is (not= h (pw/derive-hash "correct horse")) "fresh salt each time")
      (testing "the iteration count is read from the hash, not the current setting"
        (binding [pw/*iterations* 2000]
          (is (pw/check "correct horse" h)))))))

(deftest default-cost
  (is (= 600000 pw/*iterations*))
  (let [t0 (System/nanoTime)
        h (pw/derive-hash "x")]
    (is (str/includes? h "$600000$"))
    (is (> (- (System/nanoTime) t0) 5e7) "at least 50ms: slow on purpose")))

(deftest malformed-hashes-are-mismatches
  (doseq [bad [nil "" "plaintext" "pbkdf2-sha256$abc$AA==$AA==" "pbkdf2-sha256$0$AA==$AA=="
               "pbkdf2-sha256$99999999999$AA==$AA==" "pbkdf2-sha256$1000$!!$AA==" "bcrypt$1000$AA==$AA=="
               "pbkdf2-sha256$1000$AA==$AA==$extra"]]
    (is (false? (pw/check "x" bad)) (pr-str bad))))

(deftest unknown-users-cost-the-same
  (binding [pw/*iterations* 1000]
    (is (false? (pw/check-or-burn "x" nil)))
    (is (true? (pw/check-or-burn "x" (pw/derive-hash "x"))))
    (testing "an unknown user still costs one full check"
      (let [calls (atom [])]
        (with-redefs [pw/check (fn [p h] (swap! calls conj h) false)]
          (pw/check-or-burn "x" nil))
        (is (= 1 (count @calls)))
        (is (string? (first @calls)) "against a real (dummy) hash")))))
