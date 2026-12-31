require_relative "helper"

class TestCLI < Minitest::Test
  DAY = Date.new(2027, 1, 9) # puzzle 10
  ANSWER = Five::Words.daily(10)
  WRONG = (%w[moist bumpy] - [ANSWER]).first

  def setup
    @dir = Dir.mktmpdir
    @store = Five::Store.new(File.join(@dir, "games.json"))
  end

  def teardown = FileUtils.remove_entry(@dir)

  # -> [exit status, output, errors]
  def five(*args, type: "", today: DAY)
    out, err = StringIO.new, StringIO.new
    status = Five::CLI.new(input: StringIO.new(type), output: out, errors: err, env: {}, today: today, store: @store).run(args)
    [status, out.string, err.string]
  end

  def test_a_day
    _, out, = five(type: "#{WRONG}\nzzzzz\n\n")
    assert_equal 2, out.lines.size
    assert_includes out, "Not in word list"

    # Goes on where it stopped.
    status, out, = five(type: "#{ANSWER.upcase} \n")
    assert_equal 0, status
    assert_includes out, "Five 10 2/6\n\n"
    assert_includes out, "🟩🟩🟩🟩🟩\n"
    assert_includes out, "Played 1   Won 100%   Streak 1   Longest 1"

    _, out, = five(type: "#{WRONG}\n")
    assert_includes out, "already played"
    assert_equal [WRONG, ANSWER], @store.games[10].guesses

    assert_match(/\AFive 10 2\/6\n\n\S{5}\n🟩{5}\n\z/, five("share")[1])
    assert_match(/2  █{30} 1$/, five("stats")[1])
    assert_match(/^#{WRONG} +1950 -> /, five("review")[1])
    # The next day is a new puzzle.
    assert_includes five("share", today: DAY + 1)[2], "Finish today's puzzle first"
    assert_includes five("stats", today: DAY + 1)[1], "Streak 1"
  end

  def test_losing_shows_the_word
    out = five(type: "#{WRONG}\n" * 9)[1]
    assert_includes out, "The word was #{ANSWER.upcase}"
    assert_includes out, "Five 10 X/6\n"
    assert_includes out, "Won 0%"
  end

  def test_hints_are_counted_and_shown
    _, out, = five(type: "?\n")
    assert_equal "1950 words fit. Try CRATE.\n", out
    _, out, = five(type: "#{WRONG}\n?\n#{ANSWER}\n")
    assert_includes out, "2/6 (2 hints)"
    assert_includes five("share")[1], "2/6 (2 hints)"
  end

  def test_hard_mode_is_remembered
    five("--hard", type: "#{WRONG}\n")
    _, out, = five(type: "#{ANSWER}\n")
    assert_includes out, "Five 10 2/6*"
  end

  def test_hard_mode_cannot_be_added_later
    five(type: "?\n")
    assert_equal 0, five("--hard", type: "?\n")[0] # a hint alone doesn't fix the mode
    five(type: "#{WRONG}\n")
    status, _, err = five("--hard")
    assert_equal 1, status
    assert_includes err, "started without --hard"
  end

  def test_other_games_are_not_saved
    five("practice", type: "moist\n")
    out = five("evil", type: "moist\nbumpy\n")[1]
    assert_match(/Given up. It could have been [A-Z]{5}\./, out)
    assert_empty @store.games
  end

  def test_helper
    out = five("helper", "MATCH=.gggg")[1]
    assert_match(/\A\d+ possible: batch catch hatch /, out)
    assert_match(/^Try \w{5} \(leaves \d\.\d on average\)$/, out)
    word = five("helper", "--hard", "match=.gggg")[1][/^Try (\w+)/, 1]
    assert word.end_with?("atch"), word
    assert_includes five("helper")[1], "1950 possible: "
    # No common word fits, so all words are tried.
    rare = (Five::Words::GUESSES - Five::Words::ANSWERS).first
    assert_equal "1 possible: #{rare}", five("helper", "#{rare}=ggggg")[1].lines.first.chomp
    assert_includes five("helper", "crate=ggggg", "moist=ggggg")[2], "No word I know"
    %w[crate crate= crate=xxxxx cra=ggggg =ggggg crate=gggggg].each do |bad|
      assert_includes five("helper", bad)[2], "should look like", bad
    end
  end

  def test_mistakes
    assert_includes five("nonsense")[2], "Unknown command"
    assert_includes five("stats", "x")[2], "takes no"
    assert_includes five("--nonsense")[2], "invalid option"
    assert_includes five(today: Date.new(2026, 12, 30))[2], "first puzzle is on 2026-12-31"
    assert_equal 1, five("nonsense")[0]
    assert_includes five("--help")[1], "five evil"
  end

  def test_a_saved_game_that_breaks_the_rules
    File.write(@store.path, JSON.generate("version" => 1, "games" => { "10" => { "guesses" => ["zzzzz"], "hard" => false, "hints" => 0, "answer" => nil } }))
    assert_includes five[2], "doesn't fit the rules"
  end

  def test_an_old_game_keeps_its_answer
    other = (%w[crate slate] - [ANSWER]).first
    @store.save(10, game(other, WRONG, other))
    assert_includes five("share")[1], "2/6"
  end
end
