(ns visitera.topojson
  "Just enough TopoJSON to draw a world map as SVG paths.

  A TopoJSON file stores every border once, as an *arc*, and each country
  lists the arcs that go round it. Shared borders are stored once instead of
  twice, which is why the format is small. Decoding is three steps:

  1. Arcs are quantized and delta-encoded: the first point is absolute
     integer grid coordinates, every later point is the step from the one
     before. Undo the deltas, then scale and translate back to degrees.
  2. A ring is a list of arc indexes. Index i means arc i as stored, and a
     negative index ~i (that is, -i-1) means arc i walked backwards. Arcs that
     meet share their end point, so each arc after the first drops its first
     point when joined.
  3. Project longitude/latitude to x/y. An equirectangular projection is
     linear, which keeps this file short.

  world-atlas is *not* cut at the antimeridian (d3 does that when it draws),
  so Russia's and Fiji's rings step from longitude 179.9 to -179.9. Drawn
  as is, that step is a line straight across the whole map. Here such rings
  are unwrapped (a step of more than half the map width means the ring went
  round the back, so shift by one width) and, where the unwrapped ring pokes
  out past an edge, drawn a second time shifted by one map width. The SVG clips
  both copies to the map, and together they draw the country.

  The 1:50m data is far more detailed than a 1000px map can show, so arcs
  are simplified with Douglas-Peucker *after* projecting (the tolerance is in
  pixels) and *before* stitching: a border shared by two countries is one
  arc, simplified once, so neighbours still meet exactly with no slivers.")

(defn decode-arc
  "Undo delta encoding and quantization for one arc."
  [arc {:keys [scale translate]}]
  (let [[sx sy] scale
        [tx ty] translate]
    (loop [x 0, y 0, [[dx dy] & more :as pts] arc, out (transient [])]
      (if (empty? pts)
        (persistent! out)
        (let [x (+ x dx) y (+ y dy)]
          (recur x y more (conj! out [(+ tx (* x sx)) (+ ty (* y sy))])))))))

(defn decode-arcs [topology]
  (let [t (get topology "transform")]
    (mapv #(decode-arc % {:scale (get t "scale") :translate (get t "translate")})
          (get topology "arcs"))))

(defn- seg-dist2
  "Squared distance from point p to the segment a-b."
  [[px py] [ax ay] [bx by]]
  (let [dx (- bx ax) dy (- by ay)
        len2 (+ (* dx dx) (* dy dy))
        t (if (zero? len2) 0.0
              (max 0.0 (min 1.0 (/ (+ (* (- px ax) dx) (* (- py ay) dy)) len2))))
        qx (+ ax (* t dx)) qy (+ ay (* t dy))]
    (+ (* (- px qx) (- px qx)) (* (- py qy) (- py qy)))))

(defn simplify
  "Douglas-Peucker: keep the end points, find the point farthest from the
  line between them, and keep it (and recurse on both halves) only if it is
  more than `tolerance` away. Iterative, so long coastlines can't overflow
  the stack."
  [pts tolerance]
  (let [pts (vec pts) n (count pts) tol2 (* tolerance tolerance)]
    (if (< n 3)
      pts
      (let [keep (boolean-array n)]
        (aset keep 0 true)
        (aset keep (dec n) true)
        (loop [stack [[0 (dec n)]]]
          (when-let [[i j] (peek stack)]
            (let [stack (pop stack)
                  [far d] (reduce (fn [[_ best :as acc] k]
                                    (let [d (seg-dist2 (pts k) (pts i) (pts j))]
                                      (if (> d best) [k d] acc)))
                                  [nil -1.0]
                                  (range (inc i) j))]
              (if (and far (> d tol2))
                (do (aset keep far true)
                    (recur (conj stack [i far] [far j])))
                (recur stack)))))
        (into [] (keep-indexed (fn [k p] (when (aget keep k) p))) pts)))))

(defn unwrap
  "Make x continuous along `pts`: a step of more than half the map width
  is a wrap round the antimeridian, so shift everything after it."
  [pts width]
  (let [half (/ width 2.0)]
    (loop [[[x y] & more] pts, prev nil, off 0.0, out (transient [])]
      (if (nil? x)
        (persistent! out)
        (let [off (cond (nil? prev) off
                        (> (- (+ x off) prev) half) (- off width)
                        (< (- (+ x off) prev) (- half)) (+ off width)
                        :else off)
              x (+ x off)]
          (recur more x off (conj! out [x y])))))))

(defn project-arcs
  "Project every decoded arc, unwrap it, and simplify it in screen space."
  [arcs project width tolerance]
  (mapv #(simplify (unwrap (map project %) width) tolerance) arcs))

(defn arc-points
  "The points of arc index `i`; negative indexes are reversed arcs."
  [arcs i]
  (if (neg? i)
    (rseq (nth arcs (bit-not i)))
    (seq (nth arcs i))))

(defn ring
  "Stitch a ring of arc indexes into one list of points."
  [arcs indexes]
  (reduce (fn [pts i]
            (let [ps (arc-points arcs i)]
              (if (empty? pts) (into pts ps) (into pts (rest ps)))))
          []
          indexes))

(defn polygons
  "Every polygon of a geometry as a list of rings (outer ring first)."
  [arcs geometry]
  (case (get geometry "type")
    "Polygon"      [(mapv #(ring arcs %) (get geometry "arcs"))]
    "MultiPolygon" (vec (for [poly (get geometry "arcs")]
                          (mapv #(ring arcs %) poly)))
    []))

(defn equirectangular
  "Returns a fn from [lon lat] to [x y] that maps longitude -180..180 to
  0..width and latitude top-lat..bottom-lat to 0..height (y grows down)."
  [{:keys [width top-lat bottom-lat]}]
  (let [k (/ width 360.0)]
    {:project (fn [[lon lat]] [(* k (+ lon 180.0)) (* k (- top-lat lat))])
     :width   width
     :height  (* k (- top-lat bottom-lat))}))

(defn- fmt
  "One decimal place without a trailing .0, so the file stays small."
  [v]
  (let [r (/ (Math/round (* 10.0 (double v))) 10.0)]
    (if (== r (Math/rint r)) (str (long r)) (str r))))

(defn- round1 [v] (/ (Math/round (* 10.0 (double v))) 10.0))

(defn ring->path
  "SVG path data for one ring of already projected points: an absolute
  moveto, then relative linetos (short numbers keep the file small), on a
  0.1px grid. Steps that round to nothing are dropped, and a ring left with
  fewer than 3 points is a speck and dropped entirely. Each step is taken
  between *rounded* points, so rounding errors can't add up along a ring."
  [pts]
  (let [grid (dedupe (map (fn [[x y]] [(round1 x) (round1 y)]) pts))
        grid (if (= (first grid) (last grid)) (butlast grid) grid)]
    (when (>= (count grid) 3)
      (let [[[x0 y0] & more] grid]
        (str "M" (fmt x0) " " (fmt y0)
             (apply str
                    (map (fn [[ax ay] [bx by]]
                           (let [dx (fmt (- bx ax)) dy (fmt (- by ay))]
                             (str "l" dx (if (= \- (first dy)) "" " ") dy)))
                         grid more))
             "z")))))

(defn geometry->path
  "SVG path data for a whole geometry, every ring one subpath. The page
  fills with the evenodd rule, so a hole (Lesotho inside South Africa) is
  left open whichever way its ring winds."
  [projected-arcs width geometry]
  (->> (polygons projected-arcs geometry)
       (mapcat identity)
       (map #(unwrap % width))
       (mapcat (fn [r]
                 (let [xs (map first r)
                       shift (fn [dx] (map (fn [[x y]] [(+ x dx) y]) r))]
                   (cond-> [r]
                     (some #(> % width) xs) (conj (shift (- width)))
                     (some neg? xs)         (conj (shift width))))))
       (keep ring->path)
       (apply str)))
