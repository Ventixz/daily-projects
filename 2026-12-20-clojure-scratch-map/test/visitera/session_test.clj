(ns visitera.session-test
  (:require [clojure.test :refer [deftest is]]
            [visitera.session :as s]))

(deftest lifecycle
  (let [now (atom 0)
        st (s/store {:ttl-ms 1000 :clock #(deref now)})
        id (s/create! st {:identity "a@b.c"})]
    (is (= "a@b.c" (:identity (s/lookup st id))))
    (is (= 43 (count id)) "32 random bytes, base64url")
    (is (string? (:csrf (s/lookup st id))))
    (is (nil? (s/lookup st "guess")))
    (is (nil? (s/lookup st nil)))
    (reset! now 999)
    (is (some? (s/lookup st id)))
    (reset! now 1000)
    (is (nil? (s/lookup st id)) "expired")
    (is (zero? (s/size st)) "and removed")
    (let [id2 (s/create! st {:identity "x"})]
      (s/delete! st id2)
      (is (nil? (s/lookup st id2))))))

(deftest per-session-ttl
  (let [now (atom 0)
        st (s/store {:ttl-ms 10000 :clock #(deref now)})
        short (s/create! st {} 100)
        long (s/create! st {})]
    (reset! now 100)
    (is (nil? (s/lookup st short)))
    (is (some? (s/lookup st long)))))

(deftest abandoned-sessions-are-swept
  (let [now (atom 0)
        st (s/store {:ttl-ms 10 :clock #(deref now)})]
    (dotimes [_ 64] (s/create! st {}))
    (reset! now 10)
    (s/create! st {})
    (is (= 1 (s/size st)) "the 65th create swept the 64 expired ones")))

(deftest ids-and-tokens-are-unique
  (let [st (s/store {})
        ids (repeatedly 1000 #(s/create! st {}))]
    (is (= 1000 (count (set ids))))
    (is (= 1000 (count (set (map #(:csrf (s/lookup st %)) ids)))))))
