(defproject visitera "0.1.0"
  :description "Visitera: a digital scratch map of the world (Prototyping with Clojure)"
  :license {:name "MIT" :url "https://opensource.org/licenses/MIT"}
  ;; Clojars is unreachable from where this was built, so everything comes
  ;; from Maven Central, and Leiningen's default nREPL (a Clojars artifact)
  ;; is left out of the default profiles.
  :repositories ^:replace [["central" {:url "https://repo1.maven.org/maven2/" :snapshots false}]]
  :plugin-repositories ^:replace [["central" {:url "https://repo1.maven.org/maven2/" :snapshots false}]]
  :dependencies [[org.clojure/clojure "1.12.8"]
                 [org.clojure/data.json "2.5.2"]
                 [com.datomic/local "1.0.301"]]
  :source-paths ["src/clj" "src/cljc"]
  :test-paths ["test"]
  :resource-paths ["resources"]
  :main visitera.core
  :jvm-opts ["-Dclojure.main.report=stderr"]
  :aliases {"build-data" ["run" "-m" "visitera.build-data"]
            "build-cljs" ["with-profile" "+cljs" "run" "-m" "cljs.main"
                          "-co" "cljs-opts.edn" "-c" "visitera.app"]}
  :profiles {:default [:system :user :provided :dev]
             ;; fixtures for the static-file tests; never on the classpath of `lein run`
             :test {:resource-paths ["test-resources"]}
             :cljs {:source-paths ["src/cljs" "src/cljc"]
                    :dependencies [[org.clojure/clojurescript "1.12.145"]]}
             :uberjar {:aot :all}})
