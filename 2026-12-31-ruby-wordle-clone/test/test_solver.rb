require_relative "helper"

class TestSolver < Minitest::Test
  Solver = Five::Solver
  ANSWERS = Five::Words::ANSWERS
  GUESSES = Five::Words::GUESSES

  def test_tables_agree_with_the_plain_score
    random = Random.new(4)
    solver = Solver.new(ANSWERS)
    # All shapes: words with 5, 4, 3 and fewer different letters.
    words = GUESSES.group_by { |w| w.chars.uniq.size }.flat_map { |_, list| list.sample(60, random: random) }
    assert_equal [2, 3, 4, 5], words.map { |w| w.chars.uniq.size }.uniq.sort
    words.each do |word|
      scores = ANSWERS.map { |answer| Five::Score.of(word, answer) }
      assert_equal scores, ANSWERS.each_index.map { |i| solver.score(word, i) }
      sizes = scores.tally
      assert_equal (0...243).map { |n| sizes.fetch(n, 0) }, solver.split(word), word
    end
  end

  def test_measure
    solver = Solver.new(%w[batch catch hatch latch])
    assert_equal Solver::Suggestion.new("batch", 2, 2.5), solver.measure("batch") # 1 and 3: (1 + 9) / 4
    assert_equal Solver::Suggestion.new("moist", 1, 4.0), solver.measure("moist")
    assert_equal Solver::Suggestion.new("batch", 2, 1.0), solver.measure("batch", [0, 3])
  end

  def test_best_matches_a_plain_search
    random = Random.new(5)
    [*[3, 4, 5] * 10, *6..40].each do |size|
      possible = ANSWERS.sample(size, random: random)
      guesses = GUESSES.sample(300, random: random) | possible.first(2)
      all = guesses.map do |word|
        sizes = possible.map { |answer| Five::Score.of(word, answer) }.tally.values
        [-sizes.size, sizes.sum { |n| n * n }.fdiv(possible.size), possible.include?(word) ? 0 : 1]
      end
      best = Solver.new(possible).best(guesses)
      assert_equal all.min, [-best.groups, best.expected, possible.include?(best.word) ? 0 : 1]
    end
  end

  def test_uses_a_word_that_cannot_win_when_that_is_better
    rows = [row("match", ".gggg")]
    possible = Solver.possible(rows)
    assert_operator possible.size, :>=, 5
    refute_includes possible, Solver.suggest(rows).word
    # In hard mode that isn't allowed.
    hard = Solver.suggest(rows, hard: true)
    assert_nil Five::Hard.problem(hard.word, rows)
  end

  def test_one_or_two_words_left
    assert_equal "batch", Solver.new(%w[batch]).best(GUESSES).word
    assert_equal "batch", Solver.new(%w[batch catch]).best(GUESSES).word
    assert_nil Solver.suggest([row("crate", "ggggg"), row("moist", "ggggg")])
  end

  def test_the_stored_opening_is_the_best_one
    assert_equal Solver.new(ANSWERS).best(GUESSES).word, Solver::OPENING
    assert_equal Solver::OPENING, Solver.suggest([]).word
  end

  def test_review
    steps = Five::Review.of(game("crate", "moist", "crate").rows)
    assert_equal %w[moist crate], steps.map(&:word)
    assert_equal ANSWERS.size, steps[0].before
    assert_equal steps[0].after, steps[1].before
    assert_equal Solver.possible([row("moist", "....y")]).size, steps[0].after
    assert_equal 1, steps[1].after
    assert_equal Solver::OPENING, steps[0].better.word
    assert_operator steps[0].expected, :>, steps[0].better.expected
  end
end
