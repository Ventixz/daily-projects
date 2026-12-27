{-# LANGUAGE OverloadedStrings #-}

-- | A tiny typed CSS, in the spirit of the Clay library the tutorial uses.
-- Lengths, colours and class names have types, so @padding: #fff@ or a
-- misspelt class doesn't compile.
module Css
  ( Color (..), hexColor, contrast
  , Length (..), Selector, el, cls, within, hover, focused, (<+>)
  , Decl, decl, lengths, ink, Rule (..), renderCss
  , Class (..), className
  , Ink (..), Theme (..), palette, textPairs
  ) where

import Data.Char (toLower)
import Data.Text (Text)
import qualified Data.Text as T
import Data.Word (Word8)
import Numeric (showFFloat)
import Text.Printf (printf)

-- Colours ------------------------------------------------------------------

data Color = Color Word8 Word8 Word8 deriving (Eq, Show)

hexColor :: Color -> Text
hexColor (Color r g b) = T.pack (printf "#%02x%02x%02x" r g b)

-- | Contrast ratio as WCAG defines it: from 1 (the same) to 21 (black on white).
contrast :: Color -> Color -> Double
contrast a b = (max x y + 0.05) / (min x y + 0.05)
  where
    (x, y) = (luminance a, luminance b)
    luminance (Color r g bl) = 0.2126 * linear r + 0.7152 * linear g + 0.0722 * linear bl
    linear w =
      let c = fromIntegral w / 255 :: Double
      in if c <= 0.04045 then c / 12.92 else ((c + 0.055) / 1.055) ** 2.4

-- | The jobs a colour can have. The stylesheet names jobs, never colours, so
-- dark mode is a second column in 'palette' and nothing else.
data Ink = Page | Surface | Body | Muted | Accent | OnAccent | Danger | Line
  deriving (Eq, Show, Enum, Bounded)

data Theme = Light | Dark deriving (Eq, Show, Enum, Bounded)

palette :: Theme -> Ink -> Color
palette Light i = case i of
  Page     -> Color 250 248 244
  Surface  -> Color 255 255 255
  Body     -> Color 34 32 40
  Muted    -> Color 98 92 108
  Accent   -> Color 94 53 160
  OnAccent -> Color 255 255 255
  Danger   -> Color 172 30 45
  Line     -> Color 222 216 208
palette Dark i = case i of
  Page     -> Color 24 22 29
  Surface  -> Color 34 31 41
  Body     -> Color 234 230 240
  Muted    -> Color 170 162 184
  Accent   -> Color 196 167 245
  OnAccent -> Color 30 20 48
  Danger   -> Color 255 146 150
  Line     -> Color 66 60 78

-- | Every text-on-background pair the stylesheet uses. The tests check that
-- each has enough contrast.
textPairs :: [(Ink, Ink)]
textPairs =
  [(t, b) | t <- [Body, Muted, Accent, Danger], b <- [Page, Surface]] ++ [(OnAccent, Accent), (OnAccent, Danger)]

-- Class names --------------------------------------------------------------

data Class
  = Bar | Brand | Actions | Card | Meta | TagList | Badge | Button | Quiet
  | Risky | Field | Hint | Problem | Pager | Prose
  deriving (Eq, Show, Enum, Bounded)

className :: Class -> Text
className = T.pack . map toLower . show

-- Rules --------------------------------------------------------------------

data Length = Px Int | Rem Double | Pct Int | Zero

len :: Length -> Text
len l = case l of
  Px n  -> T.pack (show n) <> "px"
  Rem d -> T.pack (showFFloat Nothing d "rem")
  Pct n -> T.pack (show n) <> "%"
  Zero  -> "0"

newtype Selector = Selector [Text]

el :: Text -> Selector
el t = Selector [t]

cls :: Class -> Selector
cls c = Selector ["." <> className c]

-- | @a `within` b@: an a somewhere inside a b.
within :: Selector -> Selector -> Selector
within (Selector as) (Selector bs) = Selector [b <> " " <> a | b <- bs, a <- as]

(<+>) :: Selector -> Selector -> Selector
Selector as <+> Selector bs = Selector (as ++ bs)

hover, focused :: Selector -> Selector
hover (Selector ss) = Selector (map (<> ":hover") ss)
focused (Selector ss) = Selector (map (<> ":focus-visible") ss)

newtype Decl = Decl Text

-- | For properties that take a keyword.
decl :: Text -> Text -> Decl
decl k v = Decl (k <> ":" <> v)

lengths :: Text -> [Length] -> Decl
lengths k = decl k . T.unwords . map len

ink :: Text -> Ink -> Decl
ink k i = decl k (var i)

var :: Ink -> Text
var i = "var(--" <> T.toLower (T.pack (show i)) <> ")"

data Rule = Selector :- [Decl] | Narrow [Rule]
infix 1 :-

renderCss :: [Rule] -> Text
renderCss rules = T.concat
  [ ":root{color-scheme:light dark;", vars Light, "}\n"
  , "@media(prefers-color-scheme:dark){:root{", vars Dark, "}}\n"
  , T.concat (map rule rules) ]
  where
    vars theme = T.intercalate ";"
      ["--" <> T.toLower (T.pack (show i)) <> ":" <> hexColor (palette theme i) | i <- [minBound ..]]
    rule (Selector ss :- ds) = T.intercalate "," ss <> "{" <> T.intercalate ";" [d | Decl d <- ds] <> "}\n"
    rule (Narrow rs) = "@media(max-width:36rem){\n" <> T.concat (map rule rs) <> "}\n"
