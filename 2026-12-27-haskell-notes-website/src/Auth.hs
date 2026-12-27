{-# LANGUAGE OverloadedStrings #-}

-- | Passwords, session tokens, and telling our own forms from other sites'.
module Auth
  ( Token, newToken, tokenText, tokenHash
  , checkNewPassword, hashPassword, passwordMatches
  , sameOrigin
  , Throttle, newThrottle, attempt
  ) where

import Control.Concurrent.MVar
import qualified Crypto.KDF.BCrypt as BCrypt
import Crypto.Hash (Digest, SHA256, hash)
import Crypto.Random (getRandomBytes)
import qualified Data.ByteArray as BA
import Data.ByteArray.Encoding (Base (Base64URLUnpadded), convertToBase)
import Data.ByteString (ByteString)
import qualified Data.ByteString as B
import Data.Text (Text)
import qualified Data.Text as T
import Data.Text.Encoding (encodeUtf8)
import Data.Time (NominalDiffTime, UTCTime, addUTCTime, getCurrentTime)
import Network.HTTP.Types (RequestHeaders)

newtype Token = Token ByteString

newToken :: IO Token
newToken = do
  bytes <- getRandomBytes 32 :: IO ByteString
  pure (Token (convertToBase Base64URLUnpadded bytes))

tokenText :: Token -> ByteString
tokenText (Token t) = t

-- | The database stores this, so a stolen copy of it holds no usable cookie.
-- A fast hash is fine here because the token is 256 random bits.
tokenHash :: ByteString -> ByteString
tokenHash t = BA.convert (hash t :: Digest SHA256)

-- | bcrypt reads 72 bytes and silently ignores the rest.
checkNewPassword :: Text -> Either Text ByteString
checkNewPassword t
  | T.length t < 10 = Left "Use at least 10 characters."
  | B.length bytes > 72 = Left "Use at most 72 bytes, because bcrypt ignores the rest."
  | otherwise = Right bytes
  where bytes = encodeUtf8 t

hashPassword :: Int -> ByteString -> IO ByteString
hashPassword = BCrypt.hashPassword

passwordMatches :: ByteString -> ByteString -> Bool
passwordMatches given stored = B.length given <= 72 && BCrypt.validatePassword given stored

-- | Whether a form came from one of our own pages. Browsers send
-- @Sec-Fetch-Site@ and @Origin@ themselves and scripts can't change them. A
-- request with neither isn't from a current browser, so nobody's cookies are being abused.
sameOrigin :: RequestHeaders -> Bool
sameOrigin hs = case (lookup "Sec-Fetch-Site" hs, lookup "Origin" hs) of
  (Just site, _)      -> site == "same-origin" || site == "none"
  (_, Just origin)    -> any (\h -> origin == "https://" <> h || origin == "http://" <> h) (lookup "Host" hs)
  (Nothing, Nothing)  -> True

-- | Times of recent wrong passwords.
data Throttle = Throttle Int NominalDiffTime (MVar [UTCTime])

newThrottle :: Int -> NominalDiffTime -> IO Throttle
newThrottle limit window = Throttle limit window <$> newMVar []

-- | Runs a password check unless too many failed lately ('Nothing'). Checks
-- run one at a time, so a burst can't get in before the first failure counts,
-- and can't keep every CPU core busy with bcrypt.
attempt :: Throttle -> IO Bool -> IO (Maybe Bool)
attempt (Throttle limit window var) check = modifyMVar var $ \old -> do
  now <- getCurrentTime
  let recent = filter (> addUTCTime (negate window) now) old
  if length recent >= limit
    then pure (recent, Nothing)
    else do
      ok <- check
      ok `seq` pure (if ok then ([], Just True) else (now : recent, Just False))
