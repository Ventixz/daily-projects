{-# LANGUAGE DataKinds #-}
{-# LANGUAGE DerivingStrategies #-}
{-# LANGUAGE FlexibleInstances #-}
{-# LANGUAGE GADTs #-}
{-# LANGUAGE GeneralizedNewtypeDeriving #-}
{-# LANGUAGE MultiParamTypeClasses #-}
{-# LANGUAGE OverloadedStrings #-}
{-# LANGUAGE QuasiQuotes #-}
{-# LANGUAGE StandaloneDeriving #-}
{-# LANGUAGE TemplateHaskell #-}
{-# LANGUAGE TypeFamilies #-}
{-# LANGUAGE UndecidableInstances #-}

-- | The database. The block below becomes record types, typed columns and the
-- migration, all at compile time.
module Model where

import Control.Monad (forM_, void)
import Control.Monad.IO.Class (MonadIO)
import Data.ByteString (ByteString)
import Data.Text (Text)
import Data.Time (UTCTime)
import Database.Persist
import Database.Persist.Sql
import Database.Persist.TH

import Types

share [mkPersist sqlSettings, mkMigrate "migrateAll"] [persistLowerCase|
Note
  slug Slug
  title Text
  body Text
  published Bool
  created UTCTime
  updated UTCTime
  version Int
  UniqueSlug slug
  deriving Show
NoteTag
  note NoteId OnDeleteCascade
  tag Tag
  UniqueNoteTag note tag
Session
  tokenHash ByteString
  expires UTCTime
  UniqueToken tokenHash
Owner
  passwordHash ByteString
|]

-- | Who is asking. Every read takes one, so a new page can't forget drafts.
data Viewer = Visitor | TheOwner deriving (Eq, Show)

visible :: Viewer -> [Filter Note]
visible Visitor = [NotePublished ==. True]
visible TheOwner = []

type DB m a = SqlPersistT m a

pageSize :: Int
pageSize = 10

-- | One page of notes, newest first, and whether there are more.
listNotes :: MonadIO m => Viewer -> Maybe Tag -> PageNo -> DB m ([(Note, [Tag])], Bool)
listNotes viewer tag page = do
  narrowed <- case tag of
    Nothing -> pure []
    Just t  -> do
      ids <- map (noteTagNote . entityVal) <$> selectList [NoteTagTag ==. t] []
      pure [NoteId <-. ids]
  -- One row more than fits on the page says whether there is a next page.
  found <- selectList (visible viewer ++ narrowed)
    [Desc NoteCreated, Desc NoteId, OffsetBy ((pageInt page - 1) * pageSize), LimitTo (pageSize + 1)]
  let shown = take pageSize found
  tags <- selectList [NoteTagNote <-. map entityKey shown] [Asc NoteTagTag]
  pure ( [(n, [noteTagTag t | Entity _ t <- tags, noteTagNote t == k]) | Entity k n <- shown]
       , length found > pageSize )

findNote :: MonadIO m => Viewer -> Slug -> DB m (Maybe (Entity Note, [Tag]))
findNote viewer slug = do
  found <- selectFirst ((NoteSlug ==. slug) : visible viewer) []
  case found of
    Nothing -> pure Nothing
    Just e  -> do
      tags <- selectList [NoteTagNote ==. entityKey e] [Asc NoteTagTag]
      pure (Just (e, map (noteTagTag . entityVal) tags))

-- | A note after its form has been checked.
data Draft = Draft
  { draftTitle :: Text
  , draftBody :: Text
  , draftTags :: [Tag]
  , draftPublished :: Bool
  } deriving (Eq, Show)

-- | Takes the first free address, and leaves the choice to the unique index.
createNote :: MonadIO m => UTCTime -> Draft -> DB m Slug
createNote now d = try' 1
  where
    base = slugFromTitle (draftTitle d)
    try' n = do
      let slug = numberedSlug base n
      made <- insertUnique (Note slug (draftTitle d) (draftBody d) (draftPublished d) now now 1)
      case made of
        Just k  -> setTags k (draftTags d) >> pure slug
        Nothing -> try' (n + 1 :: Int)

data Saved = Saved | Conflict deriving (Eq, Show)

-- | Saves only if the note is still at the version the writer started from.
-- The check and the write are one UPDATE, so nothing can slip in between.
updateNote :: MonadIO m => UTCTime -> Key Note -> Int -> Draft -> DB m Saved
updateNote now k version d = do
  changed <- updateWhereCount [NoteId ==. k, NoteVersion ==. version]
    [ NoteTitle =. draftTitle d, NoteBody =. draftBody d, NotePublished =. draftPublished d
    , NoteUpdated =. now, NoteVersion +=. 1 ]
  if changed == 0 then pure Conflict else setTags k (draftTags d) >> pure Saved

setTags :: MonadIO m => Key Note -> [Tag] -> DB m ()
setTags k tags = do
  deleteWhere [NoteTagNote ==. k]
  forM_ tags (insertUnique . NoteTag k)

-- Sessions and the owner's password ----------------------------------------

addSession :: MonadIO m => UTCTime -> UTCTime -> ByteString -> DB m ()
addSession now expires hash = do
  deleteWhere [SessionExpires <=. now]
  void (insertUnique (Session hash expires))

sessionValid :: MonadIO m => UTCTime -> ByteString -> DB m Bool
sessionValid now hash = exists [SessionTokenHash ==. hash, SessionExpires >. now]

dropSession :: MonadIO m => ByteString -> DB m ()
dropSession hash = deleteWhere [SessionTokenHash ==. hash]

-- | A new password also signs everyone out.
setPasswordHash :: MonadIO m => ByteString -> DB m ()
setPasswordHash hash = do
  deleteWhere ([] :: [Filter Session])
  deleteWhere ([] :: [Filter Owner])
  insert_ (Owner hash)

passwordHash :: MonadIO m => DB m (Maybe ByteString)
passwordHash = fmap (ownerPasswordHash . entityVal) <$> selectFirst [] []
