{-# LANGUAGE OverloadedStrings #-}

-- | From requests to responses.
module App (App, Config (..), newApp, application, runDB, withDatabase, maxBody) where

import Control.Monad (void)
import Control.Monad.IO.Class (liftIO)
import Control.Monad.Logger (runNoLoggingT)
import Crypto.Hash (Digest, SHA256, hash)
import qualified Data.ByteString.Lazy as BL
import Data.ByteString (ByteString)
import qualified Data.ByteString as B
import Data.Char (isControl, isSpace)
import qualified Data.ByteString.Builder as Builder
import Data.Maybe (fromMaybe)
import Data.Pool (Pool)
import Data.Text (Text)
import qualified Data.Text as T
import Data.Text.Encoding (decodeUtf8', encodeUtf8)
import qualified Data.Text.Lazy as TL
import qualified Data.Text.Lazy.Encoding as TL
import Data.Time (NominalDiffTime, UTCTime, addUTCTime, getCurrentTime)
import Database.Persist
import Database.Persist.Sql (SqlBackend, SqlPersistT, runMigrationSilent, runSqlPool)
import Database.Persist.Sqlite (withSqlitePool)
import Network.HTTP.Types
import Network.Wai (Application, Middleware, mapResponseHeaders, rawPathInfo, rawQueryString, requestHeaders, requestMethod, responseLBS)
import Network.Wai.Middleware.RequestSizeLimit
import Text.Blaze.Html (Html)
import Text.Blaze.Html.Renderer.Text (renderHtml)
import System.IO (hPutStrLn, stderr)
import Text.Read (readMaybe)
import qualified Web.Cookie as Cookie
import Web.Scotty hiding (delete, next)

import Auth
import Model
import Route
import Style
import Types
import Views

data Config = Config
  { configName :: Text
  , configHttps :: Bool   -- ^ marks the cookie Secure
  }

data App = App { config :: Config, pool :: Pool SqlBackend, throttle :: Throttle }

-- | SQLite allows one writer at a time. One connection makes requests wait
-- their turn here instead of failing with "database is locked".
withDatabase :: Text -> (Pool SqlBackend -> IO a) -> IO a
withDatabase path use = runNoLoggingT $ withSqlitePool path 1 $ \p -> liftIO $ do
  void (runSqlPool (runMigrationSilent migrateAll) p)
  use p

newApp :: Config -> Pool SqlBackend -> IO App
newApp c p = App c p <$> newThrottle 10 (15 * 60)

-- | Each call is one transaction.
runDB :: App -> SqlPersistT IO a -> IO a
runDB app q = runSqlPool q (pool app)

styleHash :: Text
styleHash = T.take 16 (T.pack (show (hash (encodeUtf8 stylesheet) :: Digest SHA256)))

application :: App -> IO Application
application app = scottyApp $ do
  middleware secureHeaders
  middleware (requestSizeLimitMiddleware sizeLimit)
  defaultHandler $ \problem -> do
    liftIO (hPutStrLn stderr ("error: " <> TL.unpack problem))
    page app Visitor status500 (\c -> messagePage c "Something went wrong" "That's a fault on this site. Please try again.")
  -- One pattern catches everything, and our own parser picks the route.
  matchAny (function (const (Just []))) (dispatch app)
  where sizeLimit = setMaxLengthForRequest (const (pure (Just 1000000)))
          $ setOnLengthExceeded (\_ _ _ respond -> respond (responseLBS status413 [(hContentType, "text/plain")] "Too large\n"))
            defaultRequestSizeLimitSettings

-- | No scripts at all, and forms that only post back here.
secureHeaders :: Middleware
secureHeaders inner req respond = inner req (respond . mapResponseHeaders (++ extra))
  where extra =
          [ ("Content-Security-Policy", "default-src 'none'; style-src 'self'; form-action 'self'; base-uri 'none'; frame-ancestors 'none'")
          , ("X-Content-Type-Options", "nosniff")
          , ("Referrer-Policy", "same-origin") ]

dispatch :: App -> ActionM ()
dispatch app = do
  req <- request
  now <- liftIO getCurrentTime
  let method = parseMethod (requestMethod req)
      -- "GET http://host" is legal and has an empty path.
      path = if B.null (rawPathInfo req) then "/" else rawPathInfo req
      parsed = either (const Nothing) routeFromText (decodeUtf8' (path <> rawQueryString req))
      cookie = lookup sessionCookie (maybe [] Cookie.parseCookies (lookup hCookie (requestHeaders req)))
  who <- case cookie of
    Nothing -> pure Visitor
    Just t  -> do
      ok <- runQuery app (sessionValid now (tokenHash t))
      pure (if ok then TheOwner else Visitor)
  case parsed of
    Nothing -> notFoundPage app who
    Just r
      | method == Right HEAD, GET `elem` methodsFor r -> handle app now who cookie r GET
      | Right m <- method, m `elem` methodsFor r ->
          if m == POST && not (sameOrigin (requestHeaders req))
            then page app who status403 (\c -> messagePage c "Refused" "That form came from another site.")
            else handle app now who cookie r m
      | otherwise -> do
          setHeader "Allow" (TL.intercalate ", " (concatMap allowed (methodsFor r)))
          page app who status405 (\c -> messagePage c "Not allowed" "This page doesn't work that way.")
  where
    allowed GET = ["GET", "HEAD"]
    allowed m = [TL.pack (show m)]

-- | One case per route. The compiler warns when a route has none.
handle :: App -> UTCTime -> Viewer -> Maybe ByteString -> Route -> StdMethod -> ActionM ()
handle app now who cookie route method = case route of
  Index p -> list Nothing p
  Tagged t p -> list (Just t) p
  ShowNote s -> withNote s $ \(Entity _ n, tags) -> page app who status200 (\c -> notePage c n tags)
  Stylesheet h
    | h == styleHash -> do
        setHeader "Content-Type" "text/css; charset=utf-8"
        setHeader "Cache-Control" "public, max-age=31536000, immutable"
        raw (TL.encodeUtf8 (TL.fromStrict stylesheet))
    | otherwise -> notFoundPage app who

  Login next
    | method == POST -> withForm $ \form -> do
        let given = fromMaybe "" (lookup "password" form)
        result <- liftAndCatchIO $ attempt (throttle app) $
          maybe False (passwordMatches (encodeUtf8 given)) <$> runDB app passwordHash
        case result of
          Just True -> do
            token <- liftIO newToken
            db (addSession now (addUTCTime sessionLength now) (tokenHash (tokenText token)))
            setCookie (tokenText token) (Just sessionLength)
            seeOther (fromMaybe (Index firstPage) next)
          Just False -> page app who status401 (\c -> loginPage c next (Just "That's not the password."))
          Nothing -> page app who status429 (\c -> loginPage c next (Just "Too many wrong passwords. Try again in 15 minutes."))
    | who == TheOwner -> seeOther (fromMaybe (Index firstPage) next)
    | otherwise -> page app who status200 (\c -> loginPage c next Nothing)
  Logout -> do
    maybe (pure ()) (db . dropSession . tokenHash) cookie
    setCookie "" Nothing
    seeOther (Index firstPage)

  NewNote -> ownerOnly $ case method of
    POST -> withNoteForm "New note" $ \_ draft -> do
      slug <- db (createNote now draft)
      seeOther (ShowNote slug)
    _ -> page app who status200 (\c -> formPage c route "New note" [] emptyForm)
  EditNote s -> ownerOnly $ case method of
    POST -> withNoteForm "Edit note" $ \form draft -> do
      found <- db (findNote who s)
      saved <- case found of
        Nothing -> pure Conflict
        Just (Entity k _, _) -> db (updateNote now k (formVersion form) draft)
      case saved of
        Saved -> seeOther (ShowNote s)
        Conflict -> do
          -- Someone changed or deleted the note meanwhile. Either way the
          -- text that was typed goes back into a form.
          latest <- db (findNote who s)
          page app who status409 $ \c -> case latest of
            Just (Entity _ n, _) -> formPage c route "Edit note" [Changed s] form { formVersion = noteVersion n }
            Nothing -> formPage c NewNote "New note" [Deleted] form
    _ -> withNote s $ \(Entity _ n, tags) ->
      page app who status200 (\c -> formPage c route "Edit note" [] (formFor n tags))
  DeleteNote s -> ownerOnly $ withNote s $ \(Entity k n, _) -> case method of
    POST -> db (delete k) >> seeOther (Index firstPage)
    _ -> page app who status200 (\c -> deletePage c n)
  where
    db :: SqlPersistT IO a -> ActionM a
    db = runQuery app

    list tag p = do
      (notes, more) <- db (listNotes who tag p)
      if null notes && (p /= firstPage || tag /= Nothing)
        then notFoundPage app who
        else page app who status200 (\c -> listPage c tag p notes more)

    -- A draft and a missing note look the same to visitors.
    withNote s use = db (findNote who s) >>= maybe (notFoundPage app who) use

    -- Redirecting a POST would throw away what was typed, so say how to keep it.
    ownerOnly act
      | who == TheOwner = act
      | method == POST = page app who status401 (\c -> messagePage c "You're logged out"
          "Nothing was saved. Log in from another tab, then come back, go back one page and save again.")
      | otherwise = seeOther (Login (Just route))

    withForm use = do
      raw' <- body
      case traverse (\(k, v) -> (,) <$> decodeUtf8' k <*> decodeUtf8' v) (fields' raw') of
        Left _ -> page app who status400 (\c -> messagePage c "Unreadable form" "The form wasn't valid UTF-8 text.")
        Right form -> use form
    fields' = parseSimpleQuery . BL.toStrict

    withNoteForm heading use = withForm $ \fields -> do
      let get' k = fromMaybe "" (lookup k fields)
          form = NoteForm
            { formTitle = get' "title", formBody = get' "body", formTags = get' "tags"
            , formPublished = lookup "published" fields == Just "yes"
            , formVersion = fromMaybe 0 (readMaybe (T.unpack (get' "version"))) }
      case checkForm form of
        Left problems -> page app who status422 (\c -> formPage c route heading problems form)
        Right draft -> use form draft

    setCookie :: ByteString -> Maybe NominalDiffTime -> ActionM ()
    setCookie value age = setHeader "Set-Cookie" $ TL.decodeUtf8 $ Builder.toLazyByteString $ Cookie.renderSetCookie Cookie.defaultSetCookie
      { Cookie.setCookieName = sessionCookie, Cookie.setCookieValue = value, Cookie.setCookiePath = Just "/"
      , Cookie.setCookieMaxAge = Just (maybe 0 realToFrac age), Cookie.setCookieHttpOnly = True
      , Cookie.setCookieSecure = configHttps (config app), Cookie.setCookieSameSite = Just Cookie.sameSiteLax }
    sessionLength = 30 * 24 * 60 * 60

-- | Lets Scotty see database errors, so they become our own error page.
runQuery :: App -> SqlPersistT IO a -> ActionM a
runQuery app = liftAndCatchIO . runDB app

page :: App -> Viewer -> Status -> (Chrome -> Html) -> ActionM ()
page app who code view = do
  status code
  -- Pages differ between the owner and visitors, so no shared copies.
  setHeader "Cache-Control" "no-store"
  html (renderHtml (view (Chrome (configName (config app)) (Stylesheet styleHash) who)))

notFoundPage :: App -> Viewer -> ActionM ()
notFoundPage app who = page app who status404 (\c -> messagePage c "Not found" "There's no page at this address.")

-- | 303 makes the browser follow with a GET, so refreshing doesn't post again.
seeOther :: Route -> ActionM ()
seeOther route = status status303 >> setHeader "Location" (TL.fromStrict (renderRoute route))

sessionCookie :: ByteString
sessionCookie = "session"

-- | Turns what was typed into a note, or lists everything that's wrong.
checkForm :: NoteForm -> Either [Problem] Draft
checkForm f = case (problems, parseTags (formTags f)) of
  ([], Right tags) -> Right (Draft title content tags (formPublished f))
  (ps, _)          -> Left ps
  where
    title = T.unwords (T.words (T.filter (\c -> not (isControl c) || isSpace c) (formTitle f)))
    -- Forms send line ends as CR LF; this leaves just the LF.
    content = T.filter (\c -> not (isControl c) || c `elem` ("\n\t" :: String)) (formBody f)
    problems =
      [NoTitle | T.null title] ++ [TitleTooLong | T.length title > 200] ++ [BodyTooLong | T.length content > maxBody]
      ++ either (\t -> [BadTag t]) (\ts -> [TooManyTags | length ts > 10]) (parseTags (formTags f))

maxBody :: Int
maxBody = 100000
