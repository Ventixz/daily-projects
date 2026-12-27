{-# LANGUAGE OverloadedStrings #-}
{-# OPTIONS_GHC -Wno-orphans #-}

-- | Everything that needs no server and no database.
module UnitSpec (spec) where

import qualified Data.ByteString as B
import Data.Char (isAlphaNum)
import Data.Either (isLeft)
import Data.Maybe (isJust, mapMaybe)
import Data.Text (Text)
import qualified Data.Text as T
import qualified Data.Text.Lazy as TL
import System.Timeout (timeout)
import Test.Hspec
import Test.Hspec.QuickCheck (modifyMaxSuccess, prop)
import Test.QuickCheck hiding (within)
import Text.Blaze.Html.Renderer.Text (renderHtml)

import Auth
import Css
import Markdown
import Route
import Style
import Types

html :: Text -> Text
html = TL.toStrict . renderHtml . renderDoc . parseDoc

instance Arbitrary Slug where
  arbitrary = slugFromTitle . T.pack <$> listOf (elements "abc 129-")
instance Arbitrary Tag where
  arbitrary = maybe (error "no tag") id . mkTag . T.pack <$> resize 20 (listOf1 (elements "abcé日ß07"))
instance Arbitrary PageNo where
  arbitrary = maybe firstPage id . mkPageNo . T.pack . show <$> choose (1, 999999 :: Int)
instance Arbitrary Route where
  arbitrary = oneof (pure (Login Nothing) : pure Logout : (Login . Just <$> inner) : map pure [NewNote] ++ [inner])
    where inner = oneof [ Index <$> arbitrary, Tagged <$> arbitrary <*> arbitrary, ShowNote <$> arbitrary, pure NewNote
                        , EditNote <$> arbitrary, DeleteNote <$> arbitrary, Stylesheet . slugText <$> arbitrary ]

-- | Text made mostly of the characters that mean something in Markdown or HTML.
newtype Hostile = Hostile Text deriving Show
instance Arbitrary Hostile where
  arbitrary = Hostile . T.concat <$> listOf (elements
    [ "*", "**", "`", "```", "[", "]", "](", ")", "(", "\\", "\n", "\n\n", "> ", "- ", "1. ", "# ", " ", "a", "b"
    , "<script>", "\"", "'", "&", "javascript:x", "https://e.example/", "[a](javascript:x)", "[a](/x\"y)" ])

spec :: Spec
spec = do
  describe "Types" $ do
    it "makes slugs from titles" $ do
      let slug = slugText . slugFromTitle
      slug "Hello, World!" `shouldBe` "hello-world"
      slug "Don't panic" `shouldBe` "dont-panic"
      slug "日本語" `shouldBe` "note"
      slug (T.replicate 30 "word ") `shouldBe` T.intercalate "-" (replicate 14 "word")
      slug (T.replicate 200 "x") `shouldBe` T.replicate 70 "x"
    prop "every title's slug is valid, numbered or not" $ \s n ->
      let slug = numberedSlug (slugFromTitle (T.pack s)) (abs n + 1) in mkSlug (slugText slug) === Just slug
    it "refuses bad slugs" $
      mapMaybe mkSlug ["", "-a", "a-", "a--b", "A", "a b", "../x", "é", T.replicate 81 "a"] `shouldBe` []
    it "reads tags" $ do
      fmap (map tagText) (parseTags " Haskell, web dev,,haskell , Übung") `shouldBe` Right ["haskell", "web-dev", "übung"]
      parseTags "ok, c++" `shouldBe` Left "c++"
      mapMaybe mkTag ["Haskell", "a b", "a-", ""] `shouldBe` []
      parseTags (T.replicate 31 "a") `shouldSatisfy` isLeft
    it "reads page numbers" $ do
      fmap pageInt (mkPageNo "12") `shouldBe` Just 12
      mapMaybe mkPageNo ["", "0", "-1", "01", "1x", "1000000", "٣"] `shouldBe` []
    it "allows only harmless link targets" $ do
      mapMaybe (fmap urlText . mkSafeUrl) good `shouldBe` good
      mapMaybe mkSafeUrl
        [ "javascript:alert(1)", "JavaScript:x", " javascript:x", "java\tscript:x", "data:text/html,x", "vbscript:x"
        , "//evil.example", "/\\evil.example", "x:y", "", "\x01https://a" ] `shouldBe` []

  describe "Route" $ do
    prop "reads back every address it writes" $ \r -> counterexample (T.unpack (renderRoute r)) $
      routeFromText (renderRoute r) === Just r
    it "writes the addresses people see" $ do
      let tag = maybe (error "refused") id (mkTag "日本")
          two = nextPage firstPage
      renderRoute (Index firstPage) `shouldBe` "/"
      renderRoute (Index two) `shouldBe` "/?page=2"
      renderRoute (Tagged tag two) `shouldBe` "/tags/%E6%97%A5%E6%9C%AC?page=2"
      renderRoute (Login (Just NewNote)) `shouldBe` "/login?next=%2Fnew"
    it "doesn't know other addresses" $
      mapMaybe routeFromText
        [ "", "x", "/nope", "/notes", "/notes/A", "/notes/a/", "/notes/a/edit/x", "/?page=0", "/?page", "/tags/%FF"
        , "//evil.example", "https://evil.example/" ] `shouldBe` []
    it "drops a login target that isn't a page of ours" $
      map (\n -> routeFromText ("/login?next=" <> n))
        ["https://evil.example/", "//evil.example", "/%5Cevil.example", "/logout", "/login", "/login?next=/new", ""]
        `shouldBe` replicate 7 (Just (Login Nothing))

  describe "Markdown" $ do
    it "renders blocks" $ do
      html "# A\n## B\n### C\n#### D" `shouldBe` "<h2>A</h2><h3>B</h3><h4>C</h4><p>#### D</p>"
      html "one\ntwo\n\nthree" `shouldBe` "<p>one\ntwo</p><p>three</p>"
      html "- a\n  more\n- b\n\n3. c\n4. d" `shouldBe` "<ul><li>a\nmore</li><li>b</li></ul><ol start=\"3\"><li>c</li><li>d</li></ol>"
      html "> a\n> > b\n\n---" `shouldBe` "<blockquote><p>a</p><blockquote><p>b</p></blockquote></blockquote><hr>"
      html "```hs\n*x* <b>\n\n# y\n```\nz" `shouldBe` "<pre><code>*x* &lt;b&gt;\n\n# y\n</code></pre><p>z</p>"
      html "```\nnever closed" `shouldBe` "<pre><code>never closed\n</code></pre>"
      html "a\r\nb\r\n\r\nc" `shouldBe` "<p>a\nb</p><p>c</p>"
    it "stops nesting quotes at five" $
      T.count "<blockquote>" (html (T.replicate 9 ">" <> "a")) `shouldBe` 5
    it "keeps a year at the start of a line inside its sentence" $
      html "It began in\n1986. Later" `shouldBe` "<p>It began in\n1986. Later</p>"
    it "renders inline marks" $ do
      html "*a* **b** `c*d*` \\*e\\*" `shouldBe` "<p><em>a</em> <strong>b</strong> <code>c*d*</code> *e*</p>"
      html "***a***" `shouldBe` "<p><strong><em>a</em></strong></p>"
      html "*a **b***" `shouldBe` "<p><em>a <strong>b</strong></em></p>"
      html "[**x** y](/z)" `shouldBe` "<p><a href=\"/z\"><strong>x</strong> y</a></p>"
      html "[w](https://e.example/a_(b)) c" `shouldBe` "<p><a href=\"https://e.example/a_(b)\">w</a> c</p>"
      html "[](/z)" `shouldBe` "<p><a href=\"/z\">/z</a></p>"
    it "leaves marks alone that aren't a pair" $ do
      html "2 * 3 * 4" `shouldBe` "<p>2 * 3 * 4</p>"
      html "*a **b* c" `shouldBe` "<p><em>a **b</em> c</p>"
      html "[a [b](/c)" `shouldBe` "<p>[a <a href=\"/c\">b</a></p>"
      html "*a [b* c](/d)" `shouldBe` "<p><em>a [b</em> c](/d)</p>"
      html "a[0] `b" `shouldBe` "<p>a[0] `b</p>"
      html "*a * b*" `shouldBe` "<p><em>a * b</em></p>"
      html "****" `shouldBe` "<p>****</p>"
    it "shows HTML as text and drops script links" $ do
      html "<script>x</script>" `shouldBe` "<p>&lt;script&gt;x&lt;/script&gt;</p>"
      html "[a](javascript:x) b" `shouldBe` "<p>a b</p>"
      html "[a](/x\"onclick=\"y)" `shouldBe` "<p><a href=\"/x&quot;onclick=&quot;y\">a</a></p>"
    modifyMaxSuccess (const 3000) $ do
      prop "only ever writes its own tags, properly nested" $ \(Hostile t) ->
        let out = html t in counterexample (T.unpack out) (balanced out)
      prop "never links to a script" $ \(Hostile t) ->
        not ("href=\"javascript" `T.isInfixOf` html t)
    prop "keeps every word of the text" $ \(Hostile t) ->
      let letters = T.filter (\c -> c == 'a' || c == 'b')
          -- Remove what is meant to vanish: link targets and the word after a fence.
          simple = foldr (\x -> T.replace x "") t ["```", "[", "]"]
      in letters (T.replace "&amp;" "&" (withoutTags (html simple))) === letters simple
    it "takes linear time on hostile input" $ do
      let big = 100000
      done <- timeout 10000000 $ mapM_ (\p -> T.length (html (T.take big (T.replicate big p))) `shouldSatisfy` (> 0))
        ["*", "**a", "*a ", "[", "[a](", "](", "[](", "`a", "[a](((", "> ", ">", "- ", "\\", "*a **b [c ", "a\n", "[a](/b)"]
      done `shouldSatisfy` isJust
    it "makes excerpts" $ do
      excerpt 20 (parseDoc "# T\n\nSome *short* [text](/x)") `shouldBe` "Some short text"
      excerpt 12 (parseDoc "Some words, longer") `shouldBe` "Some words…"
      excerpt 5 (parseDoc "# only a heading") `shouldBe` ""

  describe "Css" $ do
    it "has readable contrast in both themes" $
      [ (theme, t, b) | theme <- [minBound ..], (t, b) <- textPairs, contrast (palette theme t) (palette theme b) < 4.5 ]
        `shouldBe` []
    it "computes contrast as WCAG does" $ do
      contrast (Color 0 0 0) (Color 255 255 255) `shouldSatisfy` (\c -> abs (c - 21) < 0.001)
      contrast (Color 118 118 118) (Color 255 255 255) `shouldSatisfy` (\c -> abs (c - 4.54) < 0.01)
    it "has a rule for every class" $
      [c | c <- [minBound ..], not (("." <> className c) `T.isInfixOf` stylesheet)] `shouldBe` []
    it "writes nested selectors for each side" $
      renderCss [(el "a" <+> el "b") `within` cls Card :- [lengths "margin" [Zero, Rem 1.5]]]
        `shouldSatisfy` (".card a,.card b{margin:0 1.5rem}\n" `T.isSuffixOf`)

  describe "Auth" $ do
    it "limits new passwords to what bcrypt can read" $ do
      checkNewPassword "short" `shouldSatisfy` isLeft
      checkNewPassword (T.replicate 73 "a") `shouldSatisfy` isLeft
      checkNewPassword (T.replicate 25 "日") `shouldSatisfy` isLeft
      fmap B.length (checkNewPassword (T.replicate 72 "a")) `shouldBe` Right 72
    it "checks passwords" $ do
      stored <- hashPassword 4 "correct horse"
      map (`passwordMatches` stored) ["correct horse", "wrong horse", ""] `shouldBe` [True, False, False]
      long <- hashPassword 4 (B.replicate 72 97)
      passwordMatches (B.replicate 73 97) long `shouldBe` False
    it "makes long, different tokens" $ do
      ts <- mapM (const (tokenText <$> newToken)) [1 .. 50 :: Int]
      map B.length ts `shouldBe` replicate 50 43
      length (filter (== head ts) ts) `shouldBe` 1
    it "tells our own forms from other sites'" $ do
      let own = [("Host", "notes.example")]
      map (sameOrigin . (++ own))
        [ [("Sec-Fetch-Site", "same-origin")], [("Sec-Fetch-Site", "none")], [("Origin", "https://notes.example")], [] ]
        `shouldBe` replicate 4 True
      map (sameOrigin . (++ own))
        [ [("Sec-Fetch-Site", "cross-site")], [("Sec-Fetch-Site", "same-site")], [("Origin", "https://evil.example")]
        , [("Origin", "null")], [("Origin", "https://notes.example.evil.example")]
        , [("Sec-Fetch-Site", "cross-site"), ("Origin", "https://notes.example")] ]
        `shouldBe` replicate 6 False
    it "stops guessing after too many failures, and a success clears them" $ do
      th <- newThrottle 3 60
      let run = mapM (attempt th . pure)
      run [False, False, True, False, False, False, True] `shouldReturn`
        [Just False, Just False, Just True, Just False, Just False, Just False, Nothing]
      forgets <- newThrottle 1 0
      mapM (attempt forgets . pure) [False, True] `shouldReturn` [Just False, Just True]
  where
    good = ["https://a.example/?q=1", "HTTP://a.example", "mailto:a@b.example", "/notes/x", "/", "#top"]

-- | Whether every tag is one the renderer knows and closes in the right order.
balanced :: Text -> Bool
balanced = go []
  where
    go open t = case T.breakOn "<" t of
      (_, "") -> null open
      (_, rest) ->
        let (tag, rest') = T.breakOn ">" (T.drop 1 rest)
            name = T.takeWhile isAlphaNum tag
            next = T.drop 1 rest'
        in case T.stripPrefix "/" tag of
             Just n -> take 1 open == [n] && go (drop 1 open) next
             Nothing | name == "hr" -> go open next
                     | name `elem` known && not ("<" `T.isInfixOf` tag) -> go (name : open) next
                     | otherwise -> False
    known = ["h2", "h3", "h4", "p", "ul", "ol", "li", "blockquote", "pre", "code", "em", "strong", "a"]

withoutTags :: Text -> Text
withoutTags t = case T.breakOn "<" t of
  (a, "") -> a
  (a, rest) -> a <> withoutTags (T.drop 1 (T.dropWhile (/= '>') rest))
