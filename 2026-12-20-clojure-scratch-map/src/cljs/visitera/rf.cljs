(ns visitera.rf
  "The core of re-frame in a page of code.

  re-frame (chapter 6) is on Clojars, which this build can't reach, so here
  is the idea it's built on, small enough to read in one go:

  - All state lives in one atom, `app-db`.
  - Nothing changes it directly. Code `dispatch`es an *event*, a vector like
    [:set-status \"FR\" :visited].
  - An event handler is a pure function. `reg-event-db` handlers take the db
    and the event and return a new db. `reg-event-fx` handlers return a map
    of *effects*, like {:db new-db :http {...} :dispatch [...]}, and
    registered effect handlers (`reg-fx`) do the side-effecting part.
  - Views read state through *subscriptions* (`reg-sub`), functions of the
    db, and `on-change` re-runs the view when the db changes.

  Events are queued and run one at a time, so a handler never sees a
  half-finished update.")

(defonce app-db (atom {}))
(defonce ^:private registry (atom {:event {} :fx {} :sub {}}))
(defonce ^:private queue #js [])
(defonce ^:private scheduled? (atom false))

(defn reg-event-db [id f]
  (swap! registry assoc-in [:event id] (fn [{:keys [db]} ev] {:db (f db ev)})))

(defn reg-event-fx [id f]
  (swap! registry assoc-in [:event id] f))

(defn reg-fx [id f]
  (swap! registry assoc-in [:fx id] f))

(defn reg-sub [id f]
  (swap! registry assoc-in [:sub id] f))

(defn subscribe
  "Run a subscription against the current db. (Real re-frame caches these
  and only re-runs them when their inputs change; here the views diff their
  own output instead.)"
  [[id & args]]
  (if-let [f (get-in @registry [:sub id])]
    (f @app-db (into [id] args))
    (throw (js/Error. (str "no subscription " id)))))

(defn- handle [[id :as ev]]
  (if-let [h (get-in @registry [:event id])]
    (let [effects (h {:db @app-db} ev)]
      ;; :db first, so other effects (like :dispatch) see the new state.
      (when (contains? effects :db) (reset! app-db (:db effects)))
      (doseq [[k v] (dissoc effects :db)]
        (if-let [fx (get-in @registry [:fx k])]
          (fx v)
          (js/console.error "no effect handler" (pr-str k)))))
    (js/console.error "no event handler" (pr-str id))))

(defn- drain []
  (reset! scheduled? false)
  (loop []
    (when (pos? (.-length queue))
      (handle (.shift queue))
      (recur))))

(defn dispatch
  "Queue an event; it runs after the current one finishes."
  [ev]
  (.push queue ev)
  (when-not @scheduled?
    (reset! scheduled? true)
    (js/setTimeout drain 0)))

(reg-fx :dispatch dispatch)
(reg-fx :dispatch-n #(doseq [ev %] (when ev (dispatch ev))))

(defn on-change
  "Call (f old-db new-db) after db changes, at most once per animation frame."
  [f]
  (let [pending (atom nil)]
    (add-watch app-db ::view
               (fn [_ _ old new]
                 (when-not @pending
                   (reset! pending old)
                   (js/requestAnimationFrame
                    (fn []
                      (let [before @pending]
                        (reset! pending nil)
                        (f before @app-db)))))))))
