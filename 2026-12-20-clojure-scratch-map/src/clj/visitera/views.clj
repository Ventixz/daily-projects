(ns visitera.views
  "HTML for the three pages (chapter 5's Selmer templates, as functions).
  Every value that came from a user goes through `esc`."
  (:require [clojure.string :as str]))

(defn esc [s]
  (str/escape (str s) {\& "&amp;" \< "&lt;" \> "&gt;" \" "&quot;" \' "&#39;"}))

(defn- layout [{:keys [title csrf body]}]
  (str "<!doctype html>
<html lang=\"en\">
<head>
<meta charset=\"utf-8\">
<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">
<meta name=\"csrf-token\" content=\"" (esc csrf) "\">
<title>" (esc title) " · Visitera</title>
<link rel=\"stylesheet\" href=\"/css/app.css\">
</head>
<body>
" body "
</body>
</html>
"))

(defn- field [{:keys [label name type value error autocomplete]}]
  (str "<label for=\"" name "\">" label "</label>"
       "<input id=\"" name "\" name=\"" name "\" type=\"" type "\""
       (when value (str " value=\"" (esc value) "\""))
       " autocomplete=\"" autocomplete "\" required"
       (when error (str " aria-invalid=\"true\" aria-describedby=\"" name "-error\"")) ">"
       (when error (str "<p class=\"field-error\" id=\"" name "-error\">" (esc error) "</p>"))))

(defn- form-page [{:keys [title action csrf errors fields submit alt]}]
  (layout
   {:title title :csrf csrf
    :body (str "<main class=\"auth\">
<h1>Visitera</h1>
<p class=\"tagline\">Your scratch map of the world</p>
<form method=\"post\" action=\"" action "\" novalidate>
<h2>" (esc title) "</h2>"
               (when-let [e (:form errors)] (str "<p class=\"form-error\" role=\"alert\">" (esc e) "</p>"))
               "<input type=\"hidden\" name=\"csrf\" value=\"" (esc csrf) "\">"
               (apply str (map field fields))
               "<button type=\"submit\">" submit "</button>
</form>
<p class=\"alt\">" alt "</p>
</main>")}))

(defn login-page [{:keys [csrf email errors]}]
  (form-page {:title "Log in" :action "/login" :csrf csrf :errors errors :submit "Log in"
              :fields [{:label "Email" :name "email" :type "email" :value email
                        :error (:email errors) :autocomplete "username"}
                       {:label "Password" :name "password" :type "password"
                        :error (:password errors) :autocomplete "current-password"}]
              :alt "No account yet? <a href=\"/register\">Register</a>"}))

(defn register-page [{:keys [csrf email errors]}]
  (form-page {:title "Register" :action "/register" :csrf csrf :errors errors :submit "Create account"
              :fields [{:label "Email" :name "email" :type "email" :value email
                        :error (:email errors) :autocomplete "username"}
                       {:label "Password (at least 8 characters)" :name "password" :type "password"
                        :error (:password errors) :autocomplete "new-password"}
                       {:label "Repeat password" :name "confirm" :type "password"
                        :error (:confirm errors) :autocomplete "new-password"}]
              :alt "Already registered? <a href=\"/login\">Log in</a>"}))

(defn map-page
  "The shell the ClojureScript app (chapter 6) renders into."
  [{:keys [csrf email]}]
  (layout
   {:title "My map" :csrf csrf
    :body (str "<header class=\"navbar\">
<span class=\"brand\">Visitera</span>
<span class=\"who\">" (esc email) "</span>
<form method=\"post\" action=\"/logout\"><input type=\"hidden\" name=\"csrf\" value=\"" (esc csrf) "\"><button type=\"submit\" class=\"link\">Log out</button></form>
</header>
<main id=\"app\" class=\"app\">
<p class=\"loading\">Loading the map…</p>
<noscript><p>The map needs JavaScript.</p></noscript>
</main>
<script src=\"/js/app.js\"></script>")}))
