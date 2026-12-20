(ns visitera.logic-test
  (:require [clojure.test :refer [deftest is testing]]
            [visitera.logic :as l]))

(deftest click-cycle
  (is (= [:to-visit :visited :not-visited :to-visit]
         (take 4 (rest (iterate l/next-status :not-visited)))))
  (is (= :to-visit (l/next-status nil))))

(deftest optimistic-updates-match-the-server
  (let [lists {:visited ["CZ" "US"] :to-visit ["FR"]}]
    (is (= :visited (l/status-of lists "US")))
    (is (= :to-visit (l/status-of lists "FR")))
    (is (= :not-visited (l/status-of lists "BR")))
    (is (= {:visited ["CZ" "FR" "US"] :to-visit []} (l/with-status lists "FR" :visited)))
    (is (= {:visited ["CZ"] :to-visit ["FR" "US"]} (l/with-status lists "US" :to-visit)))
    (is (= {:visited ["CZ" "US"] :to-visit []} (l/with-status lists "FR" :not-visited)))
    (is (= lists (l/with-status lists "US" :visited)) "already there: no duplicate")
    (is (= {:visited ["BR"] :to-visit []} (l/with-status nil "BR" :visited)) "before the first load")))

(deftest repaint-only-what-changed
  (let [a (l/status-map {:visited ["CZ" "US"] :to-visit ["FR"]})
        b (l/status-map {:visited ["CZ" "FR"] :to-visit []})]
    (is (= {"CZ" :visited "US" :visited "FR" :to-visit} a))
    (is (= #{"US" "FR"} (l/changed-ids a b)))
    (is (= #{} (l/changed-ids a a)))))
