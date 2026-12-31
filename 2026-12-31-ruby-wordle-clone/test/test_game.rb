require_relative "helper"

class TestGame < Minitest::Test
  def test_winning_and_losing
    won = game("crate", "moist", "crate")
    assert won.won? && won.over? && !won.lost?
    assert_equal "The game is over", won.guess("moist")

    last_turn = game("crate", *%w[moist moist moist moist moist crate])
    assert last_turn.won? && !last_turn.lost?

    five = game("crate", *%w[moist] * 5)
    refute five.over?
    five.guess("moist")
    assert five.lost? && five.over? && !five.won?
    refute game("crate", *%w[moist] * 9, turns: nil).over?
  end

  def test_refused_words_cost_no_turn
    game = game("crate")
    assert_equal "Not enough letters", game.guess("cra")
    assert_equal "Not enough letters", game.guess("")
    assert_equal "Not in word list", game.guess("zzzzz")
    assert_equal "Not in word list", game.guess("crates")
    assert_empty game.rows
  end

  def test_a_guess_is_copied
    typed = +"moist"
    game = game("crate", typed)
    typed.clear
    assert_equal ["moist"], game.words
  end

  def test_keyboard_keeps_the_best_colour
    # e: yellow in speed, then green in crate, then yellow again in eight.
    letters = game("crate", "speed", "crate", turns: 9).letters
    assert_equal [2, 0, 2], letters.values_at("e", "s", "c")
    assert_equal 2, game("abide", "abide").letters["e"]
    assert_equal 2, game("crane", "crate", "eight").letters["e"]
    assert_equal 1, game("crane", "eight").letters["e"]
  end

  def test_hard_mode_messages
    rows = [row("crate", "g..y.")]
    {
      "moist" => "1st letter must be C", "cigar" => "Guess must contain T", "cloth" => nil,
      "catty" => nil, # t may stay where it was yellow
    }.each { |word, problem| problem ? assert_equal(problem, Five::Hard.problem(word, rows)) : assert_nil(Five::Hard.problem(word, rows)) }

    twice = [row("geese", ".yy..")]
    assert_equal "Guess must contain 2 × E", Five::Hard.problem("eight", twice)
    assert_nil Five::Hard.problem("eject", twice)
    # Hints from an older row still count.
    assert_equal "Guess must contain T", Five::Hard.problem("moods", [row("moist", "gg..y"), row("motel", "gg...")])
  end

  def test_hard_mode_only_binds_when_on
    assert_nil game("crate", "crane").guess("moist")
    hard = game("crate", "crane", hard: true)
    assert_equal "1st letter must be C", hard.guess("moist")
    assert_equal 1, hard.rows.size
  end

  def test_the_answer_is_always_playable_in_hard_mode
    random = Random.new(2)
    3000.times do
      answer = Five::Words::ANSWERS.sample(random: random)
      rows = Five::Words::GUESSES.sample(5, random: random).map { |w| Five::Row.new(w, Five::Score.of(w, answer)) }
      assert_nil Five::Hard.problem(answer, rows), "#{answer} after #{rows}"
    end
  end
end
