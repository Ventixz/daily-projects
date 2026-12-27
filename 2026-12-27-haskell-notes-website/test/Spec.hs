module Main (main) where

import Test.Hspec

import qualified UnitSpec
import qualified WebSpec

main :: IO ()
main = hspec (UnitSpec.spec >> WebSpec.spec)
