{-# LANGUAGE OverloadedStrings #-}

-- | Values that can only be made through a check. The constructors aren't
-- exported, so holding a 'Slug' is proof that the check ran.
module Types
  ( Slug, mkSlug, slugText, slugFromTitle, numberedSlug
  , Tag, mkTag, tagText, parseTags
  , PageNo, mkPageNo, pageInt, firstPage, nextPage, prevPage
  , SafeUrl, mkSafeUrl, urlText
  ) where

import Data.Char (isAlphaNum, isAscii, isAsciiLower, isControl, isDigit, isSpace)
import Data.List (nub)
import Data.Text (Text)
import qualified Data.Text as T
import Database.Persist (PersistField (..))
import Database.Persist.Sql (PersistFieldSql (..), SqlType (SqlString))

-- | The part of a note's address after @/notes/@.
newtype Slug = Slug Text deriving (Eq, Ord, Show)

slugText :: Slug -> Text
slugText (Slug t) = t

mkSlug :: Text -> Maybe Slug
mkSlug t
  | T.length t <= 80 && dashedWords okChar t = Just (Slug t)
  | otherwise = Nothing
  where okChar c = isAsciiLower c || isDigit c

-- | Words made of allowed characters, joined by single dashes.
dashedWords :: (Char -> Bool) -> Text -> Bool
dashedWords ok = all (\w -> not (T.null w) && T.all ok w) . T.splitOn "-"

-- | Always gives a slug, even for a title with no ASCII letters at all.
slugFromTitle :: Text -> Slug
slugFromTitle title = case T.intercalate "-" (fit 70 pieces) of
  "" -> Slug "note"
  s  -> Slug s
  where
    pieces = filter (not . T.null) (T.split (not . keep) (T.toLower (T.filter (/= '\'') title)))
    keep c = isAscii c && isAlphaNum c
    -- Whole words while they fit; a first word that is too long gets cut.
    fit _ [] = []
    fit n (w : ws)
      | T.length w <= n = w : more (n - T.length w - 1) ws
      | otherwise = [T.take n w]
    more _ [] = []
    more n (w : ws)
      | T.length w <= n = w : more (n - T.length w - 1) ws
      | otherwise = []

-- | @my-note@, @my-note-2@, @my-note-3@ …
numberedSlug :: Slug -> Int -> Slug
numberedSlug s 1 = s
numberedSlug (Slug t) n = Slug (t <> "-" <> T.pack (show n))

-- | Lower-case words in any alphabet.
newtype Tag = Tag Text deriving (Eq, Ord, Show)

tagText :: Tag -> Text
tagText (Tag t) = t

mkTag :: Text -> Maybe Tag
mkTag t
  | T.length t <= 30 && T.toLower t == t && dashedWords isAlphaNum t = Just (Tag t)
  | otherwise = Nothing

-- | Reads "Haskell, web dev" as the tags haskell and web-dev. 'Left' holds the
-- first piece that can't be a tag.
parseTags :: Text -> Either Text [Tag]
parseTags = fmap nub . traverse one . filter (not . T.null) . map T.strip . T.splitOn ","
  where one raw = maybe (Left raw) Right (mkTag (T.intercalate "-" (T.words (T.toLower raw))))

newtype PageNo = PageNo Int deriving (Eq, Ord, Show)

pageInt :: PageNo -> Int
pageInt (PageNo n) = n

firstPage :: PageNo
firstPage = PageNo 1

nextPage :: PageNo -> PageNo
nextPage (PageNo n) = PageNo (n + 1)

prevPage :: PageNo -> Maybe PageNo
prevPage (PageNo n) = if n > 1 then Just (PageNo (n - 1)) else Nothing

-- | At most six digits, so turning the page into an offset can't overflow.
mkPageNo :: Text -> Maybe PageNo
mkPageNo t
  | T.null t || T.length t > 6 || not (T.all isDigit t) || T.head t == '0' = Nothing
  | otherwise = Just (PageNo (read (T.unpack t)))

-- | A link target that can't run a script.
newtype SafeUrl = SafeUrl Text deriving (Eq, Show)

urlText :: SafeUrl -> Text
urlText (SafeUrl t) = t

-- | A list of what is allowed. A list of what is forbidden (@javascript:@,
-- @data:@, @vbscript:@ …) would always be missing something.
mkSafeUrl :: Text -> Maybe SafeUrl
mkSafeUrl t
  | T.any (\c -> isControl c || isSpace c || c == '\\') t = Nothing
  | any (`T.isPrefixOf` T.toLower t) ["https://", "http://", "mailto:"] = Just (SafeUrl t)
  | "#" `T.isPrefixOf` t = Just (SafeUrl t)
  | "/" `T.isPrefixOf` t && not ("//" `T.isPrefixOf` t) = Just (SafeUrl t)
  | otherwise = Nothing

-- The database is outside the type system, so values are checked again when
-- they are read back.
instance PersistField Slug where
  toPersistValue = toPersistValue . slugText
  fromPersistValue v = fromPersistValue v >>= \t -> maybe (Left ("bad slug: " <> t)) Right (mkSlug t)

instance PersistFieldSql Slug where sqlType _ = SqlString

instance PersistField Tag where
  toPersistValue = toPersistValue . tagText
  fromPersistValue v = fromPersistValue v >>= \t -> maybe (Left ("bad tag: " <> t)) Right (mkTag t)

instance PersistFieldSql Tag where sqlType _ = SqlString
