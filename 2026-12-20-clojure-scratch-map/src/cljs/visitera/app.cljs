(ns visitera.app
  "The map page (chapter 6): events, effects, subscriptions and views."
  (:require [cljs.reader :as reader]
            [clojure.string :as str]
            [visitera.logic :as logic]
            [visitera.rf :as rf]))

;; ================================================================ effects

(defn- csrf-token []
  (some-> (js/document.querySelector "meta[name=csrf-token]") (.getAttribute "content")))

;; Every request goes through one promise chain, so they reach the server
;; one at a time and in click order. Without this, two quick clicks on one
;; country send two PUTs that can be committed in either order, and the map
;; can end up showing a different status than the database holds.
(defonce ^:private chain (atom (js/Promise.resolve nil)))

(defn- run-request [{:keys [method uri body format on-success on-failure]}]
  (-> (js/fetch uri (clj->js (cond-> {:method (str/upper-case (name method))
                                      :credentials "same-origin"
                                      :headers (cond-> {"Accept" (if (= format :json) "application/json" "application/edn")}
                                                 body (assoc "Content-Type" "application/edn"
                                                             "X-CSRF-Token" (csrf-token)))}
                               body (assoc :body (pr-str body)))))
      (.then (fn [resp] (.then (.text resp) (fn [text] [resp text]))))
      (.then (fn [[resp text]]
               (if (.-ok resp)
                 (rf/dispatch (conj on-success (if (= format :json) (js/JSON.parse text) (reader/read-string text))))
                 (rf/dispatch (conj on-failure (.-status resp))))))
      (.catch (fn [_] (rf/dispatch (conj on-failure 0))))))

(rf/reg-fx :http (fn [req] (swap! chain #(.then % (fn [] (run-request req))))))
(rf/reg-fx :redirect (fn [url] (set! (.-href js/location) url)))

;; ================================================================ events

(rf/reg-event-fx
 :initialize
 (fn [_ _]
   {:db {:lists nil :names nil :world nil :pending 0 :error nil}
    :dispatch-n [[:fetch-world] [:fetch-names] [:fetch-user-countries]]}))

(rf/reg-event-fx :fetch-world
  (fn [_ _] {:http {:method :get :uri "/world.json" :format :json
                    :on-success [:set-world] :on-failure [:load-failed]}}))

(rf/reg-event-fx :fetch-names
  (fn [_ _] {:http {:method :get :uri "/api/countries"
                    :on-success [:set-names] :on-failure [:load-failed]}}))

(rf/reg-event-fx :fetch-user-countries
  (fn [_ _] {:http {:method :get :uri "/api/user-countries"
                    :on-success [:server-lists] :on-failure [:load-failed]}}))

;; js->clj with keywords: field access on raw JS objects (.-countries) would
;; be renamed by the advanced compiler, and the map data would vanish.
(rf/reg-event-db :set-world
  (fn [db [_ world]] (assoc db :world (js->clj world :keywordize-keys true))))

(rf/reg-event-db :set-names
  (fn [db [_ countries]] (assoc db :names (into {} (map (juxt :id :name)) countries))))

;; The server's word replaces the optimistic state, but only once nothing
;; else is in flight; otherwise an older answer would undo newer clicks.
(rf/reg-event-db :server-lists
  (fn [db [_ lists]] (if (zero? (:pending db)) (assoc db :lists lists) db)))

(rf/reg-event-fx :load-failed
  (fn [{:keys [db]} [_ status]]
    (if (= 401 status)
      {:redirect "/login"}
      {:db (assoc db :error "Couldn't load your map. Check your connection and reload the page.")})))

;; Chapter 6's :update-user-countries: change the map at once (optimistic
;; update), then tell the server.
(rf/reg-event-fx :set-status
  (fn [{:keys [db]} [_ id status]]
    {:db (-> db
             (update :lists logic/with-status id status)
             (update :pending inc)
             (assoc :error nil))
     :http {:method :put :uri "/api/user-countries" :body {:id id :status status}
            :on-success [:put-done] :on-failure [:put-failed]}}))

(rf/reg-event-db :put-done
  (fn [db [_ lists]]
    (let [db (update db :pending dec)]
      (if (zero? (:pending db)) (assoc db :lists lists) db))))

;; The tutorial reports errors but leaves the optimistic colour on the map.
;; Here a failure re-fetches the real lists, so the map can't keep showing a
;; change that was never saved.
(rf/reg-event-fx :put-failed
  (fn [{:keys [db]} [_ status]]
    (if (= 401 status)
      {:redirect "/login"}
      {:db (-> db (update :pending dec)
               (assoc :error "That change wasn't saved, so your map has been reloaded."))
       :dispatch [:fetch-user-countries]})))

(rf/reg-event-fx :click
  (fn [{:keys [db]} [_ id]]
    {:dispatch [:set-status id (logic/next-status (logic/status-of (:lists db) id))]}))

;; ================================================================ subscriptions

(rf/reg-sub :ready? (fn [db _] (every? some? [(:lists db) (:names db) (:world db)])))
(rf/reg-sub :lists (fn [db _] (:lists db)))
(rf/reg-sub :status-map (fn [db _] (logic/status-map (:lists db))))
(rf/reg-sub :names (fn [db _] (:names db)))
(rf/reg-sub :error (fn [db _] (:error db)))
(rf/reg-sub :world (fn [db _] (:world db)))

;; ================================================================ views
;;
;; Reagent would re-render a virtual DOM and let React find the changes. The
;; map has ~300 SVG elements and a click changes one, so the view builds
;; the DOM once and then repaints only what changed between two db values.

(def svg-ns "http://www.w3.org/2000/svg")

(defn- el
  ([tag attrs] (el tag attrs nil))
  ([tag attrs children]
   (let [svg? (#{"svg" "path" "circle" "g" "title"} tag)
         e (if svg? (js/document.createElementNS svg-ns tag) (js/document.createElement tag))]
     (doseq [[k v] attrs :when (some? v)]
       (if (= k :text) (set! (.-textContent e) v) (.setAttribute e (name k) v)))
     (doseq [c children :when c] (.appendChild e c))
     e)))

(def labels {:visited "visited" :to-visit "want to visit" :not-visited "not visited"})

(defn- country-shapes [world names]
  (for [c (:countries world)
        :let [id (:id c)
              title #(el "title" {:text (get names id id)})
              common {:data-id id :class "country" :tabindex "0" :role "button"}]
        shape [(when (seq (:d c)) (el "path" (assoc common :d (:d c)) [(title)]))
               (when-let [[x y] (:dot c)]
                 (el "circle" (assoc common :cx x :cy y :r "2.6") [(title)]))]
        :when shape]
    shape))

(defn- build! [root]
  (let [world (rf/subscribe [:world])
        names (rf/subscribe [:names])
        svg (el "svg" {:class "world" :viewBox (str "0 0 " (:width world) " " (:height world))
                       :role "group" :aria-label "World map"}
                (concat
                 (for [u (:unclaimed world)]
                   (el "path" {:class "unclaimed" :d (:d u)} [(el "title" {:text (:name u)})]))
                 (country-shapes world names)))
        options (for [[id n] (sort-by val names)] (el "option" {:value id :text n}))
        select (el "select" {:id "finder" :aria-label "Country"} options)
        button (fn [status text] (el "button" {:type "button" :data-status (name status) :text text}))]
    (set! (.-textContent root) "")
    (doseq [c [(el "div" {:class "error-banner" :role "alert" :hidden ""})
               (el "div" {:class "legend"}
                   [(el "span" {} [(el "span" {:class "swatch to-visit"}) (el "span" {:class "count-to-visit"})])
                    (el "span" {} [(el "span" {:class "swatch visited"}) (el "span" {:class "count-visited"})])
                    (el "span" {} [(el "span" {:class "swatch not-visited"}) (el "span" {:text "Not visited"})])
                    (el "span" {:class "hint" :text "Click a country: want to visit → visited → not visited"})])
               (el "div" {:class "map-wrap"} [svg])
               (el "div" {:class "lists"}
                   [(el "section" {:class "panel"} [(el "h2" {:text "Visited"}) (el "ul" {:class "list-visited"})])
                    (el "section" {:class "panel"} [(el "h2" {:text "Want to visit"}) (el "ul" {:class "list-to-visit"})])
                    (el "section" {:class "panel finder"}
                        [(el "h2" {:text "Find a country"})
                         (el "p" {:class "empty" :text "For places too small to click, or not on the map."})
                         select
                         (el "div" {:class "row"}
                             [(button :to-visit "Want to visit") (button :visited "Visited") (button :not-visited "Clear")])])])
               (el "p" {:class "attribution"
                        :text "Map: Natural Earth 1:50m via world-atlas. Country codes: ISO 3166-1."})]]
      (.appendChild root c))
    ;; One listener for all ~300 shapes (event delegation).
    (let [activate (fn [e]
                     (when-let [t (some-> (.-target e) (.closest "[data-id]"))]
                       (.preventDefault e)
                       (rf/dispatch [:click (.getAttribute t "data-id")])))]
      (.addEventListener svg "click" activate)
      (.addEventListener svg "keydown" #(when (#{"Enter" " "} (.-key %)) (activate %))))
    (.addEventListener (.querySelector root ".finder .row") "click"
                       (fn [e]
                         (when-let [s (some-> (.-target e) (.getAttribute "data-status"))]
                           (rf/dispatch [:set-status (.-value select) (keyword s)]))))))

(defn- paint-country! [root names id status]
  (doseq [node (array-seq (.querySelectorAll root (str "[data-id=\"" id "\"]")))]
    (.setAttribute node "class" (str "country" (when (not= status :not-visited) (str " " (name status)))))
    (.setAttribute node "aria-label" (str (get names id id) ": " (labels status)))))

(defn- paint-list! [root cls ids names]
  (let [ul (.querySelector root cls)]
    (set! (.-textContent ul) "")
    (if (empty? ids)
      (.appendChild ul (el "li" {:class "empty" :text "None yet"}))
      (doseq [id (sort-by #(get names % %) ids)]
        (.appendChild ul (el "li" {} [(el "span" {:text (get names id id)})]))))))

(defn- render! [root old-db new-db]
  (when (rf/subscribe [:ready?])
    (let [fresh? (nil? (.querySelector root "svg.world"))
          _ (when fresh? (build! root))
          names (rf/subscribe [:names])
          before (if fresh? {} (logic/status-map (:lists old-db)))
          after (rf/subscribe [:status-map])
          lists (rf/subscribe [:lists])
          ids (if fresh?
                (map :id (:countries (rf/subscribe [:world])))
                (logic/changed-ids before after))]
      (doseq [id ids] (paint-country! root names id (get after id :not-visited)))
      (when (or fresh? (not= (:lists old-db) lists))
        (set! (.-textContent (.querySelector root ".count-visited")) (str "Visited (" (count (:visited lists)) ")"))
        (set! (.-textContent (.querySelector root ".count-to-visit")) (str "Want to visit (" (count (:to-visit lists)) ")"))
        (paint-list! root ".list-visited" (:visited lists) names)
        (paint-list! root ".list-to-visit" (:to-visit lists) names))))
  (when-let [banner (.querySelector root ".error-banner")]
    (let [e (rf/subscribe [:error])]
      (set! (.-textContent banner) (or e ""))
      (set! (.-hidden banner) (nil? e))))
  (when-let [e (and (not (rf/subscribe [:ready?])) (rf/subscribe [:error]))]
    (set! (.-textContent root) e)))

(defn ^:export init []
  (when-let [root (js/document.getElementById "app")]
    (rf/on-change #(render! root %1 %2))
    (rf/dispatch [:initialize])))

(init)
