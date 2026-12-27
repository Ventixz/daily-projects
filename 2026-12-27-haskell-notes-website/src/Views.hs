{-# LANGUAGE OverloadedStrings #-}

-- | The pages, as functions from data to HTML. Blaze escapes every piece of
-- text by default.
module Views
  ( Chrome (..), NoteForm (..), Problem (..), emptyForm, formFor
  , listPage, notePage, formPage, deletePage, loginPage, messagePage
  ) where

import Control.Monad (unless, when)
import Data.Text (Text)
import qualified Data.Text as T
import Data.Time (UTCTime, defaultTimeLocale, formatTime)
import Text.Blaze.Html5 (Attribute, AttributeValue, Html, toHtml, toValue, (!))
import qualified Text.Blaze.Html5 as H
import qualified Text.Blaze.Html5.Attributes as A

import Css (Class (Actions, Badge, Bar, Brand, Button, Card, Field, Hint, Meta, Pager, Prose, Quiet, Risky, TagList), className)
import qualified Css
import Markdown
import Model
import Route
import Types

-- | What every page needs to know.
data Chrome = Chrome { siteName :: Text, styleRoute :: Route, viewer :: Viewer }

classes :: [Class] -> Attribute
classes = A.class_ . toValue . T.unwords . map className

linkTo :: Route -> AttributeValue
linkTo = toValue . renderRoute

layout :: Chrome -> Text -> Html -> Html
layout chrome title content = H.docTypeHtml ! A.lang "en" $ do
  H.head $ do
    H.meta ! A.charset "utf-8"
    H.meta ! A.name "viewport" ! A.content "width=device-width, initial-scale=1"
    H.title (toHtml (if title == siteName chrome then title else title <> " · " <> siteName chrome))
    H.link ! A.rel "stylesheet" ! A.href (linkTo (styleRoute chrome))
  H.body $ do
    H.header $ H.nav ! classes [Bar] $ do
      H.a ! classes [Brand] ! A.href (linkTo (Index firstPage)) $ toHtml (siteName chrome)
      case viewer chrome of
        Visitor -> H.a ! A.href (linkTo (Login Nothing)) $ "Log in"
        TheOwner -> do
          H.a ! classes [Button] ! A.href (linkTo NewNote) $ "New note"
          postForm Logout $ H.button ! classes [Button, Quiet] $ "Log out"
    H.main content

postForm :: Route -> Html -> Html
postForm route = H.form ! A.method "post" ! A.action (linkTo route)

listPage :: Chrome -> Maybe Tag -> PageNo -> [(Note, [Tag])] -> Bool -> Html
listPage chrome tag page notes more = layout chrome heading $ do
  H.h1 (toHtml heading)
  when (null notes) $ H.p "Nothing here yet."
  mapM_ card notes
  when (more || page /= firstPage) $ H.nav ! classes [Pager] ! H.customAttribute "aria-label" "Pages" $ do
    maybe mempty (\p -> H.a ! A.rel "prev" ! A.href (linkTo (at p)) $ "← Newer") (prevPage page)
    when more $ H.a ! A.rel "next" ! A.href (linkTo (at (nextPage page))) $ "Older →"
  where
    heading = maybe (siteName chrome) (\t -> "Tagged “" <> tagText t <> "”") tag
    at = maybe Index Tagged tag
    card (n, tags) = H.article ! classes [Card] $ do
      H.h2 (H.a ! A.href (linkTo (ShowNote (noteSlug n))) $ toHtml (noteTitle n))
      dates n
      let start = excerpt 200 (parseDoc (noteBody n))
      unless (T.null start) $ H.p (toHtml start)
      tagLinks tags

dates :: Note -> Html
dates n = H.p ! classes [Meta] $ do
  day (noteCreated n)
  when (shownDay (noteUpdated n) /= shownDay (noteCreated n)) $ ", updated " >> day (noteUpdated n)
  unless (notePublished n) $ " " >> (H.span ! classes [Badge] $ "Draft")
  where
    shownDay = formatTime defaultTimeLocale "%-d %B %Y"
    day :: UTCTime -> Html
    day t = H.time ! A.datetime (toValue (formatTime defaultTimeLocale "%Y-%m-%dT%H:%MZ" t)) $ toHtml (shownDay t)

tagLinks :: [Tag] -> Html
tagLinks tags = unless (null tags) $ H.ul ! classes [TagList] ! H.customAttribute "aria-label" "Tags" $
  mapM_ (\t -> H.li (H.a ! A.href (linkTo (Tagged t firstPage)) $ toHtml (tagText t))) tags

notePage :: Chrome -> Note -> [Tag] -> Html
notePage chrome n tags = layout chrome (noteTitle n) $ do
  H.article $ do
    H.h1 (toHtml (noteTitle n))
    dates n
    H.div ! classes [Prose] $ renderDoc (parseDoc (noteBody n))
    tagLinks tags
  when (viewer chrome == TheOwner) $ H.p ! classes [Actions] $ do
    H.a ! classes [Button, Quiet] ! A.href (linkTo (EditNote (noteSlug n))) $ "Edit"
    H.a ! A.href (linkTo (DeleteNote (noteSlug n))) $ "Delete…"

-- | The form exactly as typed, so a refused form comes back as it was sent.
data NoteForm = NoteForm
  { formTitle :: Text, formBody :: Text, formTags :: Text, formPublished :: Bool, formVersion :: Int }
  deriving (Eq, Show)

emptyForm :: NoteForm
emptyForm = NoteForm "" "" "" False 0

formFor :: Note -> [Tag] -> NoteForm
formFor n tags = NoteForm (noteTitle n) (noteBody n) (T.intercalate ", " (map tagText tags)) (notePublished n) (noteVersion n)

-- | What can be wrong with a note that was sent in.
data Problem = NoTitle | TitleTooLong | BodyTooLong | BadTag Text | TooManyTags | Changed Slug | Deleted
  deriving (Eq, Show)

explain :: Problem -> Html
explain p = case p of
  NoTitle      -> "The note needs a title."
  TitleTooLong -> "The title can have at most 200 characters."
  BodyTooLong  -> "The text can have at most 100,000 characters."
  BadTag t     -> "“" >> toHtml t >> "” can't be a tag. Use letters, digits and dashes, 30 characters at most."
  TooManyTags  -> "A note can have at most 10 tags."
  Changed s    -> do
    "This note was changed somewhere else while you were editing. "
    H.a ! A.href (linkTo (ShowNote s)) ! A.target "_blank" $ "See the current version"
    ". Saving again replaces it with the text below."
  Deleted      -> "This note was deleted while you were editing. Saving makes a new one from the text below."

formPage :: Chrome -> Route -> Text -> [Problem] -> NoteForm -> Html
formPage chrome target heading problems f = layout chrome heading $ do
  H.h1 (toHtml heading)
  mapM_ (alert . explain) problems
  postForm target $ do
    H.input ! A.type_ "hidden" ! A.name "version" ! A.value (toValue (formVersion f))
    field "Title" $ H.input ! A.name "title" ! A.required "" ! A.maxlength "200" ! A.value (toValue (formTitle f))
    -- HTML drops one newline right after <textarea>. Without the extra one, a
    -- note starting with a blank line would lose it on every edit.
    field "Text" $ H.textarea ! A.name "body" ! A.rows "18" $ toHtml ("\n" <> formBody f)
    H.p ! classes [Hint] $ "Markdown: # heading, **bold**, *italic*, `code`, [link](https://…), - list, > quote, ```"
    field "Tags, separated by commas" $ H.input ! A.name "tags" ! A.value (toValue (formTags f))
    H.p $ H.label $ do
      let box = H.input ! A.type_ "checkbox" ! A.name "published" ! A.value "yes"
      if formPublished f then box ! A.checked "" else box
      " Published (anyone can read it)"
    H.p ! classes [Actions] $ H.button ! classes [Button] $ "Save"
  where field name control = H.label ! classes [Field] $ H.span name >> control

alert :: Html -> Html
alert p = H.p ! classes [Css.Problem] ! H.customAttribute "role" "alert" $ p

deletePage :: Chrome -> Note -> Html
deletePage chrome n = layout chrome "Delete note" $ do
  H.h1 "Delete this note?"
  H.p $ "“" >> toHtml (noteTitle n) >> "” will be gone for good."
  postForm (DeleteNote (noteSlug n)) $ H.p ! classes [Actions] $ do
    H.button ! classes [Button, Risky] $ "Delete"
    H.a ! A.href (linkTo (ShowNote (noteSlug n))) $ "Keep it"

loginPage :: Chrome -> Maybe Route -> Maybe Text -> Html
loginPage chrome next trouble = layout chrome "Log in" $ do
  H.h1 "Log in"
  maybe mempty (alert . toHtml) trouble
  postForm (Login next) $ do
    H.label ! classes [Field] $ do
      H.span "Password"
      H.input ! A.type_ "password" ! A.name "password" ! A.required "" ! A.autocomplete "current-password"
    H.p ! classes [Actions] $ H.button ! classes [Button] $ "Log in"

messagePage :: Chrome -> Text -> Text -> Html
messagePage chrome title text = layout chrome title $ do
  H.h1 (toHtml title)
  H.p (toHtml text)
  H.p (H.a ! A.href (linkTo (Index firstPage)) $ "All notes")
