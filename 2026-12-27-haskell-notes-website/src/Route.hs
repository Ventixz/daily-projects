{-# LANGUAGE OverloadedStrings #-}

-- | Every address on the site is a value of 'Route'. Views link to values, not
-- to strings, so a link to a page that doesn't exist doesn't compile.
module Route (Route (..), renderRoute, parseRoute, routeFromText, methodsFor) where

import Data.ByteString.Builder (toLazyByteString)
import qualified Data.ByteString.Lazy as BL
import Data.Text (Text)
import qualified Data.Text as T
import Data.Text.Encoding (decodeUtf8, encodeUtf8)
import Network.HTTP.Types

import Types

data Route
  = Index PageNo
  | Tagged Tag PageNo
  | ShowNote Slug
  | NewNote
  | EditNote Slug
  | DeleteNote Slug
  | Login (Maybe Route)   -- ^ where to go afterwards
  | Logout
  | Stylesheet Text       -- ^ named after a hash of its content
  deriving (Eq, Show)

renderRoute :: Route -> Text
renderRoute route = case route of
  Index p       -> url [] (page p)
  Tagged t p    -> url ["tags", tagText t] (page p)
  ShowNote s    -> url ["notes", slugText s] []
  NewNote       -> url ["new"] []
  EditNote s    -> url ["notes", slugText s, "edit"] []
  DeleteNote s  -> url ["notes", slugText s, "delete"] []
  Login next    -> url ["login"] [("next", Just (renderRoute r)) | Just r <- [next]]
  Logout        -> url ["logout"] []
  Stylesheet h  -> url ["style", h <> ".css"] []
  where
    page p = [("page", Just (T.pack (show (pageInt p)))) | p /= firstPage]
    url [] q = "/" <> query q
    url segments q = decodeUtf8 (build (encodePathSegments segments)) <> query q
    query q = decodeUtf8 (build (renderQueryText True q))
    build = BL.toStrict . toLazyByteString

parseRoute :: [Text] -> QueryText -> Maybe Route
parseRoute segments q = case segments of
  []                    -> Index <$> page
  ["tags", t]           -> Tagged <$> mkTag t <*> page
  ["notes", s]          -> ShowNote <$> mkSlug s
  ["new"]               -> Just NewNote
  ["notes", s, "edit"]  -> EditNote <$> mkSlug s
  ["notes", s, "delete"] -> DeleteNote <$> mkSlug s
  ["login"]             -> Just (Login next)
  ["logout"]            -> Just Logout
  ["style", f]          -> Stylesheet <$> T.stripSuffix ".css" f
  _                     -> Nothing
  where
    page = case lookup "page" q of
      Nothing -> Just firstPage
      Just v  -> v >>= mkPageNo
    -- An address we don't know is dropped, which also rules out other sites.
    next = case lookup "next" q of
      Just (Just t) -> routeFromText t >>= sensible
      _             -> Nothing
    sensible (Login _) = Nothing
    sensible Logout    = Nothing
    sensible r         = Just r

-- | Reads an address such as @/notes/hello?x=1@.
routeFromText :: Text -> Maybe Route
routeFromText t
  | not ("/" `T.isPrefixOf` t) = Nothing
  | otherwise = parseRoute (decodePathSegments (encodeUtf8 path)) (parseQueryText (encodeUtf8 q))
  where (path, q) = T.breakOn "?" t

-- | HEAD is left out because it always goes with GET.
methodsFor :: Route -> [StdMethod]
methodsFor route = case route of
  Index _      -> [GET]
  Tagged _ _   -> [GET]
  ShowNote _   -> [GET]
  NewNote      -> [GET, POST]
  EditNote _   -> [GET, POST]
  DeleteNote _ -> [GET, POST]
  Login _      -> [GET, POST]
  Logout       -> [POST]
  Stylesheet _ -> [GET]
