(ns visitera.build-data
  "Turns the vendored inputs in data/ into the two files the app reads:

    resources/migrations/countries.edn  every ISO 3166-1 country, as Datomic
                                        transaction data (chapter 4/6)
    resources/public/world.json         one SVG path per country, keyed by
                                        alpha-2, for the map (chapter 6)

  The tutorial copied a JSON list from GitHub, converted it to EDN with a web
  page and cut it down with a REPL script. This is that script, run with
  `lein build-data`, so the output can be regenerated and checked."
  (:require [clojure.data.json :as json]
            [clojure.java.io :as io]
            [clojure.pprint :as pp]
            [visitera.topojson :as topo]))

;; i18n-iso-countries gives some countries several English names. The first
;; is often the formal one; these are the names people look for on a map.
;; Each name must be unique: :country/name is a unique identity attribute.
(def preferred-names
  {"CN" "China"         "CZ" "Czechia"          "GM" "The Gambia"
   "IR" "Iran"          "KR" "South Korea"      "MK" "North Macedonia"
   "PS" "Palestine"     "RU" "Russia"           "TW" "Taiwan"
   "TZ" "Tanzania"      "US" "United States"    "CG" "Republic of the Congo"
   "CD" "Democratic Republic of the Congo"})

;; Chapter 6 leaves Antarctica off the map (it would be the widest shape on
;; it). It is still a country in the database and can be picked from the
;; list under the map.
(def off-map #{"AQ"})

;; Kosovo has no ISO 3166-1 code and no id in world-atlas, but the
;; user-assigned code XK is in the code list, so link the shape by name.
(def ids-by-feature-name {"Kosovo" "983"})

(defn read-json [path] (with-open [r (io/reader path)] (json/read r)))

(defn countries [codes names]
  (let [rows (for [[a2 a3 num] codes
                   :let [n (get names a2)
                         name (or (preferred-names a2) (if (string? n) n (first n)))]]
               {:country/name name :country/alpha-2 a2 :country/alpha-3 a3 :country/code num})
        dupes (->> rows (map :country/name) frequencies (filter #(> (val %) 1)))]
    (when (seq dupes)
      (throw (ex-info "country names must be unique" {:dupes dupes})))
    (vec (sort-by :country/alpha-2 rows))))

(defn- bbox [pts]
  (let [xs (map first pts) ys (map second pts)]
    [(apply min xs) (apply min ys) (apply max xs) (apply max ys)]))

(defn dot
  "A country too small to click (Andorra is under 1px wide at this scale)
  gets a marker: the centre of its largest polygon's bounding box, measured
  on the unsimplified outline. Island nations spread over a wide area
  (Tonga, the Marshall Islands) can have every island simplify away; they
  get a marker too (`force?`). Returns nil for countries that need none."
  [raw-arcs geoms min-size force?]
  (let [boxes (for [g geoms, poly (topo/polygons raw-arcs g)] (bbox (first poly)))
        [x0 y0 x1 y1] (bbox (mapcat (fn [[a b c d]] [[a b] [c d]]) boxes))]
    (when (or force? (< (max (- x1 x0) (- y1 y0)) min-size))
      (let [[a b c d] (apply max-key (fn [[a b c d]] (* (- c a) (- d b))) boxes)
            r #(/ (Math/round (* 10.0 (double %))) 10.0)]
        [(r (/ (+ a c) 2)) (r (/ (+ b d) 2))]))))

(defn world [topology countries-by-code opts]
  (let [{:keys [project width height]} (topo/equirectangular opts)
        decoded (topo/decode-arcs topology)
        raw-arcs (mapv #(mapv project %) decoded)
        arcs (topo/project-arcs decoded project width (:tolerance opts))
        geoms (get-in topology ["objects" "countries" "geometries"])
        path-of #(topo/geometry->path arcs width %)
        id-of #(or (get % "id") (ids-by-feature-name (get-in % ["properties" "name"])))
        ;; Australia is two features with id 036 (the mainland and Ashmore
        ;; and Cartier Islands); joining the path data makes them one shape.
        by-a2 (->> geoms
                   (filter id-of)
                   (group-by #(:country/alpha-2 (countries-by-code (id-of %))))
                   (map (fn [[a2 gs]]
                          (let [d (apply str (map path-of gs))
                                dot (dot raw-arcs gs (:min-size opts) (empty? d))]
                            (cond-> {"id" a2 "d" d} dot (assoc "dot" dot)))))
                   (remove #(off-map (get % "id")))
                   (sort-by #(get % "id")))
        unclaimed (->> geoms
                       (remove id-of)
                       (map (fn [g] {"name" (get-in g ["properties" "name"]) "d" (path-of g)}))
                       (sort-by #(get % "name")))]
    {"width" (long width) "height" (Math/round (double height))
     "countries" (vec by-a2) "unclaimed" (vec unclaimed)}))

(def map-opts {:width 1000 :top-lat 84.0 :bottom-lat -60.0 :tolerance 0.35 :min-size 4.0})

(defn -main [& _]
  (let [codes (read-json "data/iso-codes.json")
        names (get (read-json "data/iso-names-en.json") "countries")
        cs (countries codes names)
        by-code (into {} (map (juxt :country/code identity)) cs)
        w (world (read-json "data/countries-50m.json") by-code map-opts)]
    (with-open [out (io/writer "resources/migrations/countries.edn")]
      (binding [*out* out *print-namespace-maps* false]
        (println ";; Generated by `lein build-data` from data/iso-codes.json and data/iso-names-en.json")
        (println ";; (i18n-iso-countries, MIT). Do not edit by hand.")
        (pp/pprint cs)))
    (spit "resources/public/world.json" (json/write-str w))
    (println (count cs) "countries;" (count (get w "countries")) "countries on the map,"
             (count (filter #(get % "dot") (get w "countries"))) "of them as dots;"
             (count (get w "unclaimed")) "unclaimed shapes;"
             (quot (.length (io/file "resources/public/world.json")) 1024) "KiB of map")))
