{-# LANGUAGE OverloadedStrings #-}

module Main (main) where

import Control.Exception (bracket_)
import Data.Maybe (isNothing)
import qualified Data.Text as T
import qualified Data.Text.IO as T
import Network.Wai.Handler.Warp (defaultSettings, runSettings, setHost, setPort)
import System.Environment (getArgs, lookupEnv)
import System.Exit (die)
import System.IO
import Text.Read (readMaybe)

import App
import Auth
import Model

main :: IO ()
main = do
  hSetBuffering stdout LineBuffering
  args <- getArgs
  file <- T.pack . maybe "notes.db" id <$> lookupEnv "NOTES_DB"
  case args of
    ["set-password"] -> withDatabase file $ \db -> do
      app <- newApp (Config "Notes" False) db
      typed <- askPassword
      case checkNewPassword typed of
        Left trouble -> die (T.unpack trouble)
        Right bytes  -> hashPassword 12 bytes >>= runDB app . setPasswordHash
      putStrLn "Password saved. Anyone who was logged in is now logged out."
    "serve" : flags | Just (port, https) <- options flags -> withDatabase file $ \db -> do
      name <- maybe "Notes" T.pack <$> lookupEnv "NOTES_NAME"
      app <- newApp (Config name https) db
      unset <- isNothing <$> runDB app passwordHash
      if unset then die "Set a password first: notes set-password" else pure ()
      web <- application app
      putStrLn ("Listening on http://localhost:" <> show port)
      runSettings (setHost "127.0.0.1" (setPort port defaultSettings)) web
    _ -> die "Usage: notes set-password\n       notes serve [--port N] [--https]"

options :: [String] -> Maybe (Int, Bool)
options = go (3000, False)
  where
    go o [] = Just o
    go (_, h) ("--port" : n : rest) | Just p <- readMaybe n, p > 0, p < 65536 = go (p, h) rest
    go (p, _) ("--https" : rest) = go (p, True) rest
    go _ _ = Nothing

askPassword :: IO T.Text
askPassword = do
  terminal <- hIsTerminalDevice stdin
  if terminal
    then do
      putStr "New password: " >> hFlush stdout
      bracket_ (hSetEcho stdin False) (hSetEcho stdin True >> putStrLn "") T.getLine
    else T.getLine
