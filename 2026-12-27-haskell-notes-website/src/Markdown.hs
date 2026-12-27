{-# LANGUAGE OverloadedStrings #-}

-- | A small Markdown: text to a tree ('parseDoc'), then tree to HTML
-- ('renderDoc'). There is no node for raw HTML, so none can get through.
module Markdown (Doc, Block (..), Inline (..), parseDoc, parseInline, renderDoc, excerpt) where

import Data.Char (isDigit, isPunctuation, isSpace, isSymbol)
import Data.Text (Text)
import qualified Data.Text as T
import Text.Blaze.Html5 (Html, toHtml, toValue, (!))
import qualified Text.Blaze.Html5 as H
import qualified Text.Blaze.Html5.Attributes as A

import Types

type Doc = [Block]

data Block
  = Heading Int [Inline]
  | Paragraph [Inline]
  | Bullets [[Inline]]
  | Numbered Int [[Inline]]
  | Quote [Block]
  | CodeBlock Text
  | Rule
  deriving (Eq, Show)

data Inline
  = Plain Text
  | Emph [Inline]
  | Strong [Inline]
  | Code Text
  | Link SafeUrl [Inline]
  deriving (Eq, Show)

-- Blocks -------------------------------------------------------------------

parseDoc :: Text -> Doc
parseDoc = blocks maxQuotes . T.lines . T.replace "\r" "\n" . T.replace "\r\n" "\n"

-- | Every level of quoting reads its lines again, so the depth has a limit.
maxQuotes :: Int
maxQuotes = 5

blocks :: Int -> [Text] -> [Block]
blocks _ [] = []
blocks depth (l : ls)
  | blank l = blocks depth ls
  | Just _ <- fence l =
      let (code, rest) = break isFence ls
      in CodeBlock (T.unlines code) : blocks depth (drop 1 rest)
  | Just (n, t) <- heading l = Heading n (parseInline t) : blocks depth ls
  | isRule l = Rule : blocks depth ls
  | depth > 0, Just _ <- quoted l =
      let (inner, rest) = spanMaybe quoted (l : ls)
      in Quote (blocks (depth - 1) inner) : blocks depth rest
  | Just _ <- bullet l =
      let (items, rest) = listItems bullet (l : ls)
      in Bullets (map parseInline items) : blocks depth rest
  | Just (n, _) <- numbered l =
      let (items, rest) = listItems (fmap snd . numbered) (l : ls)
      in Numbered n (map parseInline items) : blocks depth rest
  | otherwise =
      let (more, rest) = break startsBlock ls
      in Paragraph (parseInline (T.intercalate "\n" (map T.strip (l : more)))) : blocks depth rest
  where
    startsBlock x = blank x || isFence x || isRule x || has (heading x) || has (bullet x)
      -- Only "1." can interrupt a paragraph, so a line that happens to start
      -- with "1986." stays part of its sentence.
      || fmap fst (numbered x) == Just 1 || (depth > 0 && has (quoted x))
    isFence = has . fence

has :: Maybe a -> Bool
has = maybe False (const True)

blank :: Text -> Bool
blank = T.all isSpace

fence :: Text -> Maybe Text
fence = T.stripPrefix "```" . T.stripStart

heading :: Text -> Maybe (Int, Text)
heading l
  | n >= 1 && n <= 3 && " " `T.isPrefixOf` rest = Just (n, T.strip rest)
  | otherwise = Nothing
  where (marks, rest) = T.span (== '#') l
        n = T.length marks

isRule :: Text -> Bool
isRule l = T.length s >= 3 && T.all (== '-') s where s = T.strip l

quoted :: Text -> Maybe Text
quoted l = (\r -> maybe r id (T.stripPrefix " " r)) <$> T.stripPrefix ">" l

bullet :: Text -> Maybe Text
bullet l = case T.stripPrefix "- " l of
  Just r  -> Just (T.strip r)
  Nothing -> T.strip <$> T.stripPrefix "* " l

numbered :: Text -> Maybe (Int, Text)
numbered l
  | T.null digits || T.length digits > 6 = Nothing
  | otherwise = (,) (read (T.unpack digits)) . T.strip <$> T.stripPrefix ". " rest
  where (digits, rest) = T.span isDigit l

spanMaybe :: (a -> Maybe b) -> [a] -> ([b], [a])
spanMaybe f (x : xs) | Just y <- f x = let (ys, rest) = spanMaybe f xs in (y : ys, rest)
spanMaybe _ xs = ([], xs)

-- | Items, each with any indented lines that carry it on.
listItems :: (Text -> Maybe Text) -> [Text] -> ([Text], [Text])
listItems marker (l : ls) | Just t <- marker l =
  let (more, rest) = span (\x -> not (blank x) && "  " `T.isPrefixOf` x) ls
      (items, rest') = listItems marker rest
  in (T.intercalate "\n" (t : map T.strip more) : items, rest')
listItems _ ls = ([], ls)

-- Inline text --------------------------------------------------------------

data Mark = Star | StarStar | Bracket deriving Eq

markText :: Mark -> Text
markText Star = "*"
markText StarStar = "**"
markText Bracket = "["

-- | Something opened and not closed yet, with its contents so far, newest first.
data Frame = Frame Mark [Inline]

-- | One pass, left to right, with a stack of open marks. Each kind of mark is
-- on the stack at most once, so the stack never holds more than three frames
-- and hostile input such as 100,000 brackets takes linear time.
parseInline :: Text -> [Inline]
parseInline = go ' ' [] []
  where
    -- prev: the character before; stack: innermost first; out: finished, newest first
    go :: Char -> [Frame] -> [Inline] -> Text -> [Inline]
    go prev stack out t = case T.uncons t of
      Nothing -> finish stack out
      Just (c, rest) -> case c of
        '\\' | Just (e, rest') <- T.uncons rest, isPunctuation e || isSymbol e ->
                 let (s, o) = add (Plain (T.singleton e)) stack out in go e s o rest'
        '`'  | (code, end) <- T.breakOn "`" rest, not (T.null end), not (T.null code) ->
                 let (s, o) = add (Code code) stack out in go '`' s o (T.drop 1 end)
        '*'  | "**" `T.isPrefixOf` rest, Frame Star _ : _ <- stack -> star Star prev stack out rest
             | Just rest' <- T.stripPrefix "*" rest -> star StarStar prev stack out rest'
             | otherwise -> star Star prev stack out rest
        '['  -> let (s, o) = forget Bracket stack out in go '[' (Frame Bracket [] : s) o rest
        ']'  | isOpen Bracket stack, Just (target, rest') <- destination rest ->
                 let (inner, s, o) = close Bracket stack out
                     nodes = case mkSafeUrl target of
                       Just u  -> [Link u (if null inner then [Plain target] else inner)]
                       Nothing -> inner
                     (s', o') = foldl (\(a, b) n -> add n a b) (s, o) nodes
                 in go ')' s' o' rest'
        _    -> let (run, rest') = T.span (`notElem` ("\\`*[]" :: String)) t
                    piece = if T.null run then T.singleton c else run
                    (s, o) = add (Plain piece) stack out
                in go (T.last piece) s o (if T.null run then rest else rest')

    star mark prev stack out rest
      | isOpen mark stack && not (isSpace prev) =
          let (inner, s, o) = close mark stack out
              node = if mark == Star then Emph inner else Strong inner
              (s', o') = if null inner then add (Plain (markText mark <> markText mark)) s o else add node s o
          in go '*' s' o' rest
      | not (isOpen mark stack), Just (n, _) <- T.uncons rest, not (isSpace n) =
          go '*' (Frame mark [] : stack) out rest
      | otherwise = let (s, o) = add (Plain (markText mark)) stack out in go '*' s o rest

    finish [] out = tidy (reverse out)
    finish (Frame m xs : more) out = case more of
      [] -> finish [] (xs ++ Plain (markText m) : out)
      Frame m' ys : more' -> finish (Frame m' (xs ++ Plain (markText m) : ys) : more') out

isOpen :: Mark -> [Frame] -> Bool
isOpen m = any (\(Frame m' _) -> m' == m)

add :: Inline -> [Frame] -> [Inline] -> ([Frame], [Inline])
add x [] out = ([], x : out)
add x (Frame m xs : more) out = (Frame m (x : xs) : more, out)

-- | Turns an open mark back into ordinary text. Marks inside it stay open.
forget :: Mark -> [Frame] -> [Inline] -> ([Frame], [Inline])
forget _ [] out = ([], out)
forget m (Frame m' xs : more) out
  | m /= m' = let (s, o) = forget m more out in (Frame m' xs : s, o)
  | otherwise = case more of
      [] -> ([], xs ++ Plain (markText m) : out)
      Frame p ys : more' -> (Frame p (xs ++ Plain (markText m) : ys) : more', out)

-- | Closes a mark that is known to be open. Anything opened inside it and
-- never closed becomes ordinary text.
close :: Mark -> [Frame] -> [Inline] -> ([Inline], [Frame], [Inline])
close m stack out = case stack of
  Frame m' xs : more
    | m' == m -> (tidy (reverse xs), more, out)
    | otherwise -> let (s, o) = forget m' stack out in close m s o
  [] -> ([], [], out)

-- | Joins neighbouring pieces of plain text.
tidy :: [Inline] -> [Inline]
tidy xs = case span isPlain xs of
  ([], [])       -> []
  ([], x : rest) -> x : tidy rest
  (ps, rest)     -> Plain (T.concat [t | Plain t <- ps]) : tidy rest
  where isPlain (Plain _) = True
        isPlain _ = False

-- | The @(address)@ after a link's text, with balanced round brackets inside.
-- It gives up at the next square bracket, so no text is searched twice.
destination :: Text -> Maybe (Text, Text)
destination t = do
  s <- T.stripPrefix "(" t
  n <- scan (0 :: Int) 0 (T.unpack s)
  Just (T.take n s, T.drop (n + 1) s)
  where
    scan :: Int -> Int -> String -> Maybe Int
    scan depth n (c : cs) = case c of
      ')' | depth == 0 -> Just n
          | otherwise -> scan (depth - 1) (n + 1) cs
      '(' -> scan (depth + 1) (n + 1) cs
      _ | isSpace c || c == '[' || c == ']' -> Nothing
        | otherwise -> n `seq` scan depth (n + 1) cs
    scan _ _ [] = Nothing

-- HTML ---------------------------------------------------------------------

-- | The page already has an h1, so headings in a note start at h2.
renderDoc :: Doc -> Html
renderDoc = mapM_ block
  where
    block b = case b of
      Heading 1 xs  -> H.h2 (inlines xs)
      Heading 2 xs  -> H.h3 (inlines xs)
      Heading _ xs  -> H.h4 (inlines xs)
      Paragraph xs  -> H.p (inlines xs)
      Bullets items -> H.ul (mapM_ (H.li . inlines) items)
      Numbered 1 items -> H.ol (mapM_ (H.li . inlines) items)
      Numbered n items -> H.ol ! A.start (toValue n) $ mapM_ (H.li . inlines) items
      Quote bs      -> H.blockquote (renderDoc bs)
      CodeBlock t   -> H.pre (H.code (toHtml t))
      Rule          -> H.hr
    inlines = mapM_ inline
    inline i = case i of
      Plain t   -> toHtml t
      Emph xs   -> H.em (inlines xs)
      Strong xs -> H.strong (inlines xs)
      Code t    -> H.code (toHtml t)
      Link u xs -> H.a ! A.href (toValue (urlText u)) $ inlines xs

-- | The start of the first paragraph, as plain text.
excerpt :: Int -> Doc -> Text
excerpt n doc = case [plain xs | Paragraph xs <- doc] of
  [] -> ""
  t : _ | T.length t <= n -> t
        | otherwise -> T.dropWhileEnd (\c -> isSpace c || isPunctuation c) (wholeWords (T.take n t)) <> "…"
  where
    plain = T.unwords . T.words . T.concat . map one
    one i = case i of
      Plain t   -> t
      Code t    -> t
      Emph xs   -> T.concat (map one xs)
      Strong xs -> T.concat (map one xs)
      Link _ xs -> T.concat (map one xs)
    wholeWords t = let w = T.dropWhileEnd (not . isSpace) t in if T.null w then t else w
