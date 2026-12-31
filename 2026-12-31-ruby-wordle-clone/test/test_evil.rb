require_relative "helper"

class TestEvil < Minitest::Test
  def test_keeps_the_biggest_group
    evil = Five::Evil.new(%w[batch catch hatch latch crate])
    assert_equal ".gggg", letters(evil.reply("match"))
    assert_equal %w[batch catch hatch latch], evil.left
  end

  def test_never_gives_in_on_a_tie
    evil = Five::Evil.new(%w[batch catch])
    refute_equal Five::Score::WIN, evil.reply("batch")
    assert_equal ["catch"], evil.left
    assert_equal Five::Score::WIN, evil.reply("catch")
  end

  # Of equally big groups, the one with less colour.
  def test_ties_tell_the_player_little
    assert_equal ".....", letters(Five::Evil.new(%w[crane bumpy]).reply("crate"))
    assert_equal ".....", letters(Five::Evil.new(%w[bumpy crane]).reply("crate"))
  end

  def test_replies_are_never_a_lie
    random = Random.new(3)
    100.times do
      evil = Five::Evil.new
      game = Five::Game.new(evil, turns: nil)
      5.times do
        before = evil.left
        game.guess(Five::Words::GUESSES.sample(random: random))
        # Exactly the words that fit every reply so far, and no other reply would have left more.
        assert_equal Five::Solver.possible(game.rows), evil.left
        sizes = Five::Solver.new(before).split(game.rows.last.word)
        assert_equal sizes.max, evil.left.size
      end
      refute_empty evil.left
    end
  end

  def test_it_can_be_beaten
    game = Five::Game.new(Five::Evil.new, turns: nil)
    game.guess(Five::Solver.suggest(game.rows).word) until game.over? || game.rows.size > 20
    assert game.won?
    assert_operator game.rows.size, :<=, 7
  end
end
