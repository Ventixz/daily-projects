{-# LANGUAGE OverloadedStrings #-}

-- | How the site looks.
module Style (stylesheet) where

import Data.Text (Text)

import Css

stylesheet :: Text
stylesheet = renderCss
  [ el "*" :- [decl "box-sizing" "border-box"]
  , el "body" :-
      [ lengths "margin" [Zero], ink "background" Page, ink "color" Body
      , decl "font" "1.0625rem/1.65 Georgia,'Times New Roman',serif" ]
  , el "main" <+> cls Bar :-
      [lengths "max-width" [Rem 44], decl "margin-inline" "auto", lengths "padding" [Rem 1, Rem 1.25]]
  , cls Bar <+> cls Actions <+> cls Pager :-
      [decl "display" "flex", decl "flex-wrap" "wrap", decl "align-items" "center", lengths "gap" [Rem 0.75]]
  , cls Bar <+> cls Actions <+> cls Pager <+> cls Meta <+> cls TagList <+> cls Field <+> cls Hint
      <+> cls Badge <+> cls Button <+> cls Problem :-
      [decl "font-family" "system-ui,sans-serif"]
  , cls Brand :- [decl "font-weight" "700", decl "margin-right" "auto", decl "text-decoration" "none"]
  , el "h1" :- [decl "line-height" "1.2", lengths "font-size" [Rem 2.1], lengths "margin" [Rem 1, Zero, Rem 0.5]]
  , el "h2" <+> el "h3" <+> el "h4" :- [decl "line-height" "1.3", lengths "margin" [Rem 1.6, Zero, Rem 0.4]]
  , el "h1" <+> el "h2" <+> cls Prose :- [decl "overflow-wrap" "anywhere"]
  , el "a" :- [ink "color" Accent, decl "text-underline-offset" "0.15em"]
  , hover (el "a") :- [decl "text-decoration-thickness" "2px"]
  , focused (el "a" <+> el "button" <+> el "input" <+> el "textarea") :-
      [decl "outline" "3px solid var(--accent)", lengths "outline-offset" [Px 2]]
  , cls Card :-
      [ ink "background" Surface, decl "border" "1px solid var(--line)", lengths "border-radius" [Px 10]
      , lengths "padding" [Rem 1.1, Rem 1.3], lengths "margin" [Rem 1, Zero] ]
  , el "h2" `within` cls Card :- [lengths "margin" [Zero], lengths "font-size" [Rem 1.3]]
  , el "p" `within` cls Card :- [lengths "margin" [Rem 0.4, Zero]]
  , cls Meta <+> cls Hint :- [ink "color" Muted, lengths "font-size" [Rem 0.9], lengths "margin" [Rem 0.3, Zero]]
  , cls TagList :-
      [ decl "display" "flex", decl "flex-wrap" "wrap", lengths "gap" [Rem 0.3, Rem 0.9]
      , decl "list-style" "none", lengths "padding" [Zero], lengths "margin" [Rem 0.6, Zero]
      , lengths "font-size" [Rem 0.9] ]
  , cls Badge :-
      [ decl "border" "1px solid currentColor", lengths "border-radius" [Px 99], ink "color" Danger
      , lengths "padding" [Rem 0.05, Rem 0.55], lengths "font-size" [Rem 0.8] ]
  , cls Button :-
      [ ink "background" Accent, ink "color" OnAccent, decl "border" "1px solid transparent"
      , lengths "border-radius" [Px 7], lengths "padding" [Rem 0.5, Rem 1], lengths "font-size" [Rem 0.95]
      , decl "text-decoration" "none", decl "cursor" "pointer", decl "display" "inline-block"
      , decl "line-height" "1.4" ]
  , cls Quiet :- [decl "background" "transparent", ink "color" Accent, decl "border-color" "currentColor"]
  , cls Risky :- [ink "background" Danger]
  , cls Field :- [decl "display" "block", lengths "margin" [Rem 1, Zero]]
  , (el "input" <+> el "textarea") `within` cls Field :-
      [ decl "display" "block", lengths "width" [Pct 100], lengths "padding" [Rem 0.55, Rem 0.7]
      , lengths "margin-top" [Rem 0.25], decl "font" "inherit", ink "color" Body, ink "background" Surface
      , decl "border" "1px solid var(--muted)", lengths "border-radius" [Px 7] ]
  , el "textarea" `within` cls Field :-
      [decl "font-family" "ui-monospace,monospace", lengths "font-size" [Rem 0.95], decl "resize" "vertical"]
  , cls Problem :-
      [ink "color" Danger, decl "border-left" "4px solid currentColor", lengths "padding" [Rem 0.3, Rem 0.9]]
  , cls Pager :- [decl "justify-content" "space-between", lengths "margin" [Rem 1.5, Zero]]
  , el "pre" `within` cls Prose :-
      [ ink "background" Surface, decl "border" "1px solid var(--line)", lengths "border-radius" [Px 7]
      , lengths "padding" [Rem 0.8, Rem 1], decl "overflow-x" "auto", decl "overflow-wrap" "normal" ]
  , el "code" `within` cls Prose :- [decl "font-family" "ui-monospace,monospace", decl "font-size" "0.9em"]
  , el "blockquote" `within` cls Prose :-
      [ decl "border-left" "4px solid var(--line)", lengths "margin" [Rem 1, Zero]
      , lengths "padding" [Zero, Rem 1.1], ink "color" Muted ]
  , el "hr" `within` cls Prose :- [decl "border" "0", decl "border-top" "1px solid var(--line)"]
  , Narrow [el "h1" :- [lengths "font-size" [Rem 1.7]], cls Card :- [lengths "padding" [Rem 0.9, Rem 1]]]
  ]
