(ns visitera.logic
  "The client's pure state logic, in .cljc so the JVM test suite can check
  it without a browser.

  The client keeps the user's lists in the same shape the API returns:
  {:visited [\"CZ\" \"US\"] :to-visit [\"FR\"]}.")

(defn next-status
  "What a click does (chapter 6's get-next-status):
  not visited -> want to visit -> visited -> not visited."
  [status]
  (case status
    :to-visit :visited
    :visited  :not-visited
    :to-visit))

(defn status-of [lists id]
  (cond (some #{id} (:visited lists))  :visited
        (some #{id} (:to-visit lists)) :to-visit
        :else                          :not-visited))

(defn with-status
  "`lists` with `id` moved to `status`: the optimistic update the client
  draws before the server answers. Mirrors visitera.db/status-tx, and keeps
  the lists sorted like the server does."
  [lists id status]
  (let [drop-id (fn [xs] (vec (remove #{id} xs)))
        add-id (fn [xs] (vec (sort (conj (drop-id xs) id))))
        lists (-> lists (update :visited drop-id) (update :to-visit drop-id))]
    (case status
      :visited  (update lists :visited add-id)
      :to-visit (update lists :to-visit add-id)
      lists)))

(defn status-map
  "{\"FR\" :to-visit, \"US\" :visited}: what the map colours by."
  [lists]
  (merge (zipmap (:to-visit lists) (repeat :to-visit))
         (zipmap (:visited lists) (repeat :visited))))

(defn changed-ids
  "Countries whose status differs between two status maps: the only map
  shapes that need repainting after a change."
  [before after]
  (into #{} (filter #(not= (get before %) (get after %)))
        (concat (keys before) (keys after))))
