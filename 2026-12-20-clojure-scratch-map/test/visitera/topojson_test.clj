(ns visitera.topojson-test
  (:require [clojure.data.json :as json]
            [clojure.java.io :as io]
            [clojure.string :as str]
            [clojure.test :refer [deftest is testing]]
            [visitera.build-data :as build]
            [visitera.topojson :as topo]))

(deftest decoding-arcs
  (testing "deltas are summed, then scaled and translated"
    (is (= [[10 20] [12 23] [10 23]]
           (topo/decode-arc [[5 10] [1 3] [-1 0]] {:scale [2 1] :translate [0 10]})))))

(deftest stitching-rings
  (let [arcs [[[0 0] [1 0] [1 1]]   ;; arc 0
              [[1 1] [0 1] [0 0]]]] ;; arc 1
    (is (= [[0 0] [1 0] [1 1] [0 1] [0 0]] (topo/ring arcs [0 1]))
        "the shared point is kept once")
    (is (= [[0 0] [0 1] [1 1] [1 0] [0 0]] (topo/ring arcs [-2 -1]))
        "~i walks arc i backwards: -1 is arc 0, -2 is arc 1")))

(deftest polygons-and-multipolygons
  (let [arcs [[[0 0] [1 0] [0 0]] [[5 5] [6 5] [5 5]]]]
    (is (= 1 (count (topo/polygons arcs {"type" "Polygon" "arcs" [[0]]}))))
    (is (= 2 (count (topo/polygons arcs {"type" "MultiPolygon" "arcs" [[[0]] [[1]]]}))))
    (is (= [] (topo/polygons arcs {"type" "Point"})))))

(deftest projection
  (let [{:keys [project height]} (topo/equirectangular {:width 360 :top-lat 90 :bottom-lat -90})]
    (is (= 180.0 height))
    (is (= [0.0 0.0] (project [-180 90])))
    (is (= [180.0 90.0] (project [0 0])))
    (is (= [360.0 180.0] (project [180 -90])))))

(deftest simplification
  (testing "points within tolerance of the line go, the corner stays"
    (is (= [[0 0] [10 0] [10 10]]
           (topo/simplify [[0 0] [5 0.1] [10 0] [10 5] [10 10]] 0.5))))
  (testing "end points always stay, short inputs are untouched"
    (is (= [[0 0] [1 1]] (topo/simplify [[0 0] [1 1]] 5)))
    (is (= [[0 0] [9 0]] (topo/simplify [[0 0] [3 0.2] [6 -0.2] [9 0]] 1))))
  (testing "a long wavy line (a detailed coastline) doesn't overflow the stack"
    (let [wave (map (fn [i] [(* i 0.01) (Math/sin (* i 0.01))]) (range 100000))
          out (topo/simplify wave 0.01)]
      (is (< 50 (count out) 5000))
      (is (= (first wave) (first out)))
      (is (= (last wave) (last out))))))

(deftest antimeridian
  (testing "a step of more than half the width is a wrap"
    (is (= [[995.0 0] [1005.0 0] [1010.0 1]] (topo/unwrap [[995 0] [5 0] [10 1]] 1000)))
    (is (= [[5.0 0] [-5.0 0]] (topo/unwrap [[5 0] [995 0]] 1000)))
    (is (= [[100.0 0] [600.0 0]] (topo/unwrap [[100 0] [600 0]] 1000)) "under half: left alone"))
  (testing "a ring poking out past the right edge is drawn again from the left"
    (let [d (topo/geometry->path [[[990 10] [1010 10] [1010 20] [990 20] [990 10]]] 1000
                                 {"type" "Polygon" "arcs" [[0]]})]
      (is (= 2 (count (re-seq #"M" d))))
      (is (str/includes? d "M990 10"))
      (is (str/includes? d "M-10 10")))))

(deftest path-output
  (is (= "M0 0l10 0l0 10z" (topo/ring->path [[0 0] [10 0] [10 10] [0 0]])))
  (is (= "M1.5 2l-1.5-2l3 0z" (topo/ring->path [[1.5 2] [0 0] [3 0]])) "no space before a minus sign")
  (is (nil? (topo/ring->path [[0 0] [0.01 0] [0 0.02] [0 0]])) "a speck that rounds to one point is dropped")
  (testing "steps are taken between rounded points, so error can't accumulate"
    (let [pts (map (fn [i] [(* i 0.04) 0]) (range 1000))
          d (topo/ring->path (concat pts [[40 5]]))
          steps (map parse-double (re-seq #"(?<=l)[-0-9.]+" d))]
      (is (< (Math/abs (- 40.0 (reduce + 0.0 steps))) 1e-9)))))

(deftest the-generated-map
  ;; Checks resources/public/world.json as committed against the inputs.
  (let [w (json/read-str (slurp (io/resource "public/world.json")))
        codes (set (map first (json/read-str (slurp "data/iso-codes.json"))))
        ids (map #(get % "id") (get w "countries"))]
    (is (= {"width" 1000 "height" 400} (select-keys w ["width" "height"])))
    (is (= (count ids) (count (set ids))) "one entry per country (Australia's two features merged)")
    (is (every? codes ids))
    (is (not-any? #{"AQ"} ids) "Antarctica is off the map, as in chapter 6")
    (is (some #{"XK"} ids) "Kosovo is linked by name")
    (is (every? #(or (seq (get % "d")) (get % "dot")) (get w "countries")) "everything listed can be clicked")
    (is (= #{"Indian Ocean Ter." "N. Cyprus" "Siachen Glacier" "Somaliland"}
           (set (map #(get % "name") (get w "unclaimed")))))
    (testing "every coordinate is inside the map, apart from wrapped copies"
      (let [ys (for [c (get w "countries") [_ y] (re-seq #"M[-0-9.]+ ([-0-9.]+)" (get c "d"))] (parse-double y))]
        (is (every? #(<= -1 % 401) ys))))
    (is (< (.length (io/file (io/resource "public/world.json"))) (* 160 1024)) "small enough to load quickly")))

(deftest regenerating-gives-the-same-file
  ;; If the build code changes, the committed output must be rebuilt.
  (let [names (get (build/read-json "data/iso-names-en.json") "countries")
        cs (build/countries (build/read-json "data/iso-codes.json") names)
        by-code (into {} (map (juxt :country/code identity)) cs)
        w (build/world (build/read-json "data/countries-50m.json") by-code build/map-opts)]
    (is (= (json/read-str (slurp (io/resource "public/world.json"))) (json/read-str (json/write-str w))))
    (is (= cs (vec (read-string (slurp (io/resource "migrations/countries.edn"))))))))
