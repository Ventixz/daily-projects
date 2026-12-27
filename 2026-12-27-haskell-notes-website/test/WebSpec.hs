{-# LANGUAGE OverloadedStrings #-}

-- | The whole site, called as a function, on an in-memory database.
module WebSpec (spec) where

import Control.Concurrent (forkIO, newEmptyMVar, putMVar, takeMVar)
import Control.Monad (forM, forM_, replicateM_)
import Control.Monad.IO.Class (liftIO)
import Data.ByteString (ByteString)
import qualified Data.ByteString as B
import qualified Data.ByteString.Char8 as BC
import qualified Data.ByteString.Lazy as BL
import Data.List (sort)
import Data.Text (Text)
import qualified Data.Text as T
import Data.Text.Encoding (decodeUtf8, encodeUtf8)
import Data.Time
import Database.Persist hiding (get)
import Database.Persist.Sql (rawExecute)
import Network.HTTP.Types
import Network.Wai
import Network.Wai.Test
import Test.Hspec

import App
import Auth
import Model hiding (Session)
import qualified Model

type Form = [(ByteString, Text)]

site :: (App -> Session a) -> IO a
site use = withDatabase ":memory:" $ \db -> do
  app <- newApp (Config "My notes" False) db
  hashPassword 4 "correct horse" >>= runDB app . setPasswordHash
  web <- application app
  runSession (use app) web

send :: Method -> ByteString -> RequestHeaders -> BL.ByteString -> Session SResponse
send m path hs content = srequest $ SRequest (setPath defaultRequest { requestMethod = m, requestHeaders = hs } path) content

get :: ByteString -> Session SResponse
get path = send "GET" path [] ""

post :: ByteString -> Form -> Session SResponse
post path = postWith [("Sec-Fetch-Site", "same-origin")] path

postWith :: RequestHeaders -> ByteString -> Form -> Session SResponse
postWith hs path form = send "POST" path ((hContentType, "application/x-www-form-urlencoded") : hs)
  (BL.fromStrict (renderSimpleQuery False [(k, encodeUtf8 v) | (k, v) <- form]))

login :: Session SResponse
login = post "/login" [("password", "correct horse")]

logOutHere :: Session ()
logOutHere = deleteClientCookie "session"

code :: SResponse -> Int
code = statusCode . simpleStatus

text :: SResponse -> Text
text = decodeUtf8 . BL.toStrict . simpleBody

location :: SResponse -> Maybe ByteString
location = lookup "Location" . simpleHeaders

shows', lacks :: SResponse -> Text -> Session ()
shows' r t = liftIO (T.unpack (text r) `shouldContain` T.unpack t)
lacks r t = liftIO (T.unpack (text r) `shouldNotContain` T.unpack t)

is :: (Show a, Eq a) => a -> a -> Session ()
is a b = liftIO (a `shouldBe` b)

note :: Text -> Text -> Form
note title body = [("title", title), ("body", body), ("tags", "haskell, web"), ("published", "yes")]

spec :: Spec
spec = describe "Site" $ do
  it "publishes a note" $ site $ \_ -> do
    _ <- login
    r <- post "/new" (note "Hello <World>" "Some *text*\r\nmore")
    (code r, location r) `is` (303, Just "/notes/hello-world")
    logOutHere
    page <- get "/notes/hello-world"
    page `shows'` "<h1>Hello &lt;World&gt;</h1>"
    page `shows'` "<p>Some <em>text</em>\nmore</p>"
    page `shows'` "href=\"/tags/haskell\""
    page `lacks` "Edit"
    home <- get "/"
    home `shows'` "href=\"/notes/hello-world\""
    home `shows'` "<p>Some text more</p>"
    tagged <- get "/tags/web"
    tagged `shows'` "/notes/hello-world"

  it "gives two notes with one title two addresses" $ site $ \_ -> do
    _ <- login
    rs <- mapM (\_ -> post "/new" (note "Same" "x")) [1 .. 3 :: Int]
    map location rs `is` map Just ["/notes/same", "/notes/same-2", "/notes/same-3"]

  it "hides drafts from visitors everywhere" $ site $ \_ -> do
    _ <- login
    _ <- post "/new" [("title", "Secret"), ("body", "x"), ("tags", "hidden")]
    own <- mapM get ["/notes/secret", "/", "/tags/hidden"]
    forM_ own (`shows'` "Draft")
    logOutHere
    rs <- mapM get ["/notes/secret", "/tags/hidden", "/notes/no-such-note"]
    map code rs `is` [404, 404, 404]
    text (head rs) `is` text (rs !! 2)
    home <- get "/"
    home `lacks` "Secret"

  it "lets only the owner write" $ site $ \app -> do
    _ <- login
    _ <- post "/new" (note "Mine" "x")
    logOutHere
    gets <- mapM get ["/new", "/notes/mine/edit", "/notes/mine/delete"]
    map location gets `is` map Just
      ["/login?next=%2Fnew", "/login?next=%2Fnotes%2Fmine%2Fedit", "/login?next=%2Fnotes%2Fmine%2Fdelete"]
    posts <- mapM (`post` (("version", "1") : note "Theirs" "y")) ["/new", "/notes/mine/edit", "/notes/mine/delete"]
    map code posts `is` [401, 401, 401]
    titles <- liftIO (runDB app (map (noteTitle . entityVal) <$> selectList [] []))
    titles `is` ["Mine"]

  it "refuses forms from other sites" $ site $ \app -> do
    _ <- login
    rs <- forM [[("Sec-Fetch-Site", "cross-site")], [("Host", "a"), ("Origin", "https://evil.example")]] $ \hs ->
      postWith hs "/new" (note "Forged" "x")
    map code rs `is` [403, 403]
    n <- liftIO (runDB app (count ([] :: [Filter Note])))
    n `is` 0

  it "edits a note at the same address" $ site $ \_ -> do
    _ <- login
    _ <- post "/new" (note "First" "\n\nx & </textarea>")
    form <- get "/notes/first/edit"
    form `shows'` "<textarea name=\"body\" rows=\"18\">\n\n\nx &amp; &lt;/textarea&gt;</textarea>"
    form `shows'` "value=\"haskell, web\""
    r <- post "/notes/first/edit" [("title", "Second"), ("body", "y"), ("tags", "new"), ("published", "yes"), ("version", "1")]
    location r `is` Just "/notes/first"
    page <- get "/notes/first"
    page `shows'` "<h1>Second</h1>"
    page `lacks` "/tags/web"
    old <- get "/tags/web"
    code old `is` 404

  it "doesn't overwrite a change made in another tab" $ site $ \_ -> do
    _ <- login
    _ <- post "/new" (note "Shared" "start")
    a <- post "/notes/shared/edit" (("version", "1") : note "Shared" "from A")
    b <- post "/notes/shared/edit" (("version", "1") : note "Shared" "from B")
    (code a, code b) `is` (303, 409)
    b `shows'` "from B"
    b `shows'` "name=\"version\" value=\"2\""
    page <- get "/notes/shared"
    page `shows'` "from A"
    again <- post "/notes/shared/edit" (("version", "2") : note "Shared" "from B")
    code again `is` 303

  it "gives the text back if the note was deleted meanwhile" $ site $ \_ -> do
    _ <- login
    _ <- post "/new" (note "Gone" "x")
    _ <- post "/notes/gone/delete" []
    r <- post "/notes/gone/edit" (("version", "1") : note "Gone" "precious")
    code r `is` 409
    r `shows'` "precious"
    r `shows'` "action=\"/new\""

  it "lets exactly one of many simultaneous edits win" $ do
    codes <- withDatabase ":memory:" $ \db -> do
      app <- newApp (Config "n" False) db
      now <- getCurrentTime
      let draft = Draft "T" "b" [] True
      _ <- runDB app (createNote now draft)
      Just (Entity k _) <- runDB app (selectFirst [] [])
      boxes <- forM [1 .. 20 :: Int] $ \_ -> do
        box <- newEmptyMVar
        _ <- forkIO (runDB app (updateNote now k 1 draft) >>= putMVar box)
        pure box
      mapM takeMVar boxes
    length (filter (== Saved) codes) `shouldBe` 1

  it "asks before deleting, then deletes the tags too" $ site $ \app -> do
    _ <- login
    _ <- post "/new" (note "Bye" "x")
    ask <- get "/notes/bye/delete"
    ask `shows'` "Delete this note?"
    still <- get "/notes/bye"
    code still `is` 200
    r <- post "/notes/bye/delete" []
    location r `is` Just "/"
    gone <- get "/notes/bye"
    code gone `is` 404
    tags <- liftIO (runDB app (count ([] :: [Filter NoteTag])))
    tags `is` 0

  it "lists every problem and keeps what was typed" $ site $ \app -> do
    _ <- login
    r <- post "/new" [("title", " \t"), ("body", T.replicate (maxBody + 1) "x"), ("tags", "ok, c++"), ("published", "yes")]
    code r `is` 422
    mapM_ (r `shows'`) ["needs a title", "at most 100,000", "“c++” can&#39;t be a tag", "value=\"ok, c++\"", "checked"]
    many <- post "/new" [("title", T.replicate 201 "t"), ("tags", T.intercalate "," (map (T.pack . show) [1 .. 11 :: Int]))]
    mapM_ (many `shows'`) ["at most 200", "at most 10 tags"]
    full <- post "/new" [("title", "Full"), ("body", T.replicate maxBody "日")]
    code full `is` 303
    n <- liftIO (runDB app (count ([] :: [Filter Note])))
    n `is` 1

  it "cleans control characters out" $ site $ \app -> do
    _ <- login
    _ <- post "/new" [("title", "a\0b\nc"), ("body", "x\0\ESC\ty\r\nz")]
    saved <- liftIO (runDB app (fmap entityVal <$> selectFirst [] []))
    fmap noteTitle saved `is` Just "ab c"
    fmap noteBody saved `is` Just "x\ty\nz"

  it "splits the list into pages, newest first" $ site $ \app -> do
    liftIO $ forM_ [1 .. 21 :: Integer] $ \i -> do
      let when' = UTCTime (fromGregorian 2026 1 1) (fromInteger i)
      runDB app (createNote when' (Draft ("N" <> T.pack (show i)) "" [] True))
    pages <- mapM get ["/", "/?page=2", "/?page=3", "/?page=4"]
    map code pages `is` [200, 200, 200, 404]
    let titles r = [t | t <- map (T.takeWhile (/= '<')) (drop 1 (T.splitOn "\">" (text r))), "N" `T.isPrefixOf` t, t /= "New note"]
    map titles (take 3 pages) `is` [["N" <> T.pack (show i) | i <- is'] | is' <- [[21, 20 .. 12], [11, 10 .. 2], [1 :: Int]]]
    head pages `lacks` "Newer"
    head pages `shows'` "href=\"/?page=2\""
    pages !! 1 `shows'` "href=\"/?page=3\""
    pages !! 1 `shows'` "rel=\"prev\" href=\"/\""
    pages !! 2 `lacks` "Older"

  it "logs in, goes on to the page asked for, and logs out" $ site $ \app -> do
    wrong <- post "/login?next=%2Fnew" [("password", "wrong horse")]
    code wrong `is` 401
    wrong `shows'` "action=\"/login?next=%2Fnew\""
    lookup "Set-Cookie" (simpleHeaders wrong) `is` Nothing
    r <- post "/login?next=%2Fnew" [("password", "correct horse")]
    location r `is` Just "/new"
    let cookie = maybe "" id (lookup "Set-Cookie" (simpleHeaders r))
        token = BC.takeWhile (/= ';') (B.drop 8 cookie)
    mapM_ (liftIO . (BC.unpack cookie `shouldContain`)) ["Path=/", "HttpOnly", "SameSite=Lax", "Max-Age=2592000"]
    stored <- liftIO (runDB app (map (sessionTokenHash . entityVal) <$> selectList [] []))
    stored `is` [tokenHash token]
    out <- post "/logout" []
    code out `is` 303
    -- The old cookie is worthless even if someone kept a copy. The test
    -- browser's own, now empty, cookie would replace the one sent here.
    logOutHere
    reused <- send "GET" "/new" [("Cookie", "session=" <> token)] ""
    code reused `is` 303

  it "never sends anyone to another site after login" $ site $ \_ -> do
    rs <- mapM (\n -> post ("/login?next=" <> n) [("password", "correct horse")])
      ["https%3A%2F%2Fevil.example", "%2F%2Fevil.example", "%2F%5Cevil.example"]
    map location rs `is` replicate 3 (Just "/")

  it "ends sessions when they expire or the password changes" $ site $ \app -> do
    now <- liftIO getCurrentTime
    let try' t = code <$> (deleteClientCookie "session" >> send "GET" "/new" [("Cookie", "session=" <> t)] "")
    liftIO $ runDB app (addSession now (addUTCTime 100 now) (tokenHash "fresh"))
    liftIO $ runDB app (insert_ (Model.Session (tokenHash "old") (addUTCTime (-1) now)))
    first <- mapM try' ["fresh", "old", "other"]
    first `is` [200, 303, 303]
    liftIO $ runDB app (addSession now (addUTCTime 100 now) (tokenHash "newer"))
    left <- liftIO (runDB app (count ([] :: [Filter Model.Session])))
    left `is` 2
    liftIO (runDB app (setPasswordHash "x"))
    later <- try' "fresh"
    later `is` 303

  it "blocks password guessing" $ site $ \_ -> do
    replicateM_ 10 (post "/login" [("password", "wrong horse")])
    r <- login
    code r `is` 429

  it "marks the cookie Secure behind HTTPS" $ withDatabase ":memory:" $ \db -> do
    app <- newApp (Config "n" True) db
    hashPassword 4 "correct horse" >>= runDB app . setPasswordHash
    r <- application app >>= runSession login
    fmap BC.unpack (lookup "Set-Cookie" (simpleHeaders r)) `shouldSatisfy` maybe False (T.isInfixOf "; Secure" . T.pack)

  it "answers wrong methods with 405 and the right ones" $ site $ \_ -> do
    rs <- sequence [post "/" [], get "/logout", send "PUT" "/new" [] "", send "BREW" "/" [] ""]
    [(code r, lookup "Allow" (simpleHeaders r)) | r <- rs] `is`
      [(405, Just "GET, HEAD"), (405, Just "POST"), (405, Just "GET, HEAD, POST"), (405, Just "GET, HEAD")]
    h <- send "HEAD" "/" [] ""
    code h `is` 200

  it "refuses oversized and unreadable forms" $ site $ \_ -> do
    _ <- login
    let big = BL.replicate 1000001 120
        sized len = SRequest (setPath defaultRequest { requestMethod = "POST", requestBodyLength = len } "/new") big
    rs <- mapM (srequest . sized) [KnownLength 1000001, ChunkedBody]
    map code rs `is` [413, 413]
    bad <- send "POST" "/new" [] "title=%FF"
    code bad `is` 400

  it "sends the stylesheet under its own hash, and safety headers with everything" $ site $ \_ -> do
    home <- get "/"
    let href = encodeUtf8 (T.takeWhile (/= '"') (snd (T.breakOnEnd "href=\"" (fst (T.breakOn ".css" (text home)))) <> ".css"))
    css <- get href
    lookup "Cache-Control" (simpleHeaders css) `is` Just "public, max-age=31536000, immutable"
    css `shows'` ".card"
    stale <- get "/style/0000.css"
    map code [css, stale] `is` [200, 404]
    forM_ [home, css, stale] $ \r ->
      sort [k | (k, _) <- simpleHeaders r, k `elem` ["Content-Security-Policy", "X-Content-Type-Options", "Referrer-Policy"]]
        `is` sort ["Content-Security-Policy", "X-Content-Type-Options", "Referrer-Policy"]
    lookup "Cache-Control" (simpleHeaders home) `is` Just "no-store"

  it "shows its own page when the database fails" $ site $ \app -> do
    liftIO (runDB app (rawExecute "ALTER TABLE note RENAME TO lost" []))
    r <- get "/"
    code r `is` 500
    r `shows'` "Something went wrong"
    r `lacks` "SQLite"
