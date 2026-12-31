require_relative "helper"

class TestStore < Minitest::Test
  Store = Five::Store

  def setup
    @dir = Dir.mktmpdir
    @store = Store.new(File.join(@dir, "deep", "games.json"))
  end

  def teardown = FileUtils.remove_entry(@dir)

  def test_round_trip
    assert_equal({}, @store.games)
    @store.save(3, game("crate", "moist"), hints: 1)
    @store.save(4, game("crate", "crate", hard: true))
    games = Store.new(@store.path).games
    assert_equal [["moist"], false, 1, nil], games[3].deconstruct_keys(nil).values
    assert_equal [["crate"], true, 0, "crate"], games[4].deconstruct_keys(nil).values
    assert games[4].won? && games[4].finished?
    refute games[3].finished? || games[3].won?
    @store.save(3, game("crate", *%w[moist] * 6))
    lost = @store.games[3]
    assert lost.finished? && !lost.won?
    assert_equal %w[games.json games.json.lock], Dir.children(File.dirname(@store.path)).sort
  end

  def test_two_windows
    @store.save(1, game("crate", "moist", "crane"))
    [%w[moist], %w[moist slate crate], []].each do |words|
      error = assert_raises(Store::Problem) { @store.save(1, game("crate", *words)) }
      assert_match(/another window/, error.message)
    end
    assert_equal %w[moist crane], @store.games[1].guesses
    @store.save(1, game("crate", "moist", "crane", "crate"))
  end

  def test_saving_at_the_same_time_loses_nothing
    pids = (1..8).map { |n| fork { @store.save(n, game("crate", "moist")); exit!(0) } }
    pids.each { |pid| assert Process.wait2(pid).last.success? }
    assert_equal (1..8).to_a, @store.games.keys.sort
  end

  def test_damaged_files_are_refused_and_left_alone
    good = { "guesses" => ["moist"], "hard" => false, "hints" => 0, "answer" => nil }
    whole = ->(game, number = "1") { JSON.generate("version" => 1, "games" => { number => game }) }
    bad = ["", "{", "[]", "3", '{"version":1}', '{"version":2,"games":{}}', whole.(good, "x"), whole.(7), whole.({}),
           whole.(good.merge("guesses" => "moist")), whole.(good.merge("guesses" => ["\e[2Jab"])),
           whole.(good.merge("guesses" => [5])), whole.(good.merge("guesses" => ["moist"] * 7)),
           whole.(good.merge("hints" => "1")), whole.(good.merge("answer" => "no")),
           whole.(good.merge("guesses" => [], "answer" => "crate")), "\xff\xfe"]
    FileUtils.mkdir_p(File.dirname(@store.path))
    bad.each do |text|
      File.binwrite(@store.path, text)
      assert_raises(Store::Problem, text) { @store.games }
      assert_raises(Store::Problem, text) { @store.save(9, game("crate", "moist")) }
      assert_equal text.b, File.binread(@store.path)
    end
    File.write(@store.path, whole.(good))
    assert_equal ["moist"], @store.games[1].guesses
  end

  def test_where_it_is
    assert_equal "/x/five/games.json", Store.default_path("XDG_STATE_HOME" => "/x")
    expected = File.join(Dir.home, ".local/state/five/games.json")
    ["", "relative", nil].each { |dir| assert_equal expected, Store.default_path("XDG_STATE_HOME" => dir) }
  end
end

class TestStats < Minitest::Test
  def saved(turns) = Five::Store::Saved.new(["moist"] * (turns - 1) + ["crate"], false, 0, "crate")
  LOST = Five::Store::Saved.new(["moist"] * 6, false, 0, "crate")
  OPEN = Five::Store::Saved.new(["moist"], false, 0, nil)

  def test_nothing_played
    stats = Five::Stats.new({}, 5)
    assert_equal [0, 0, 0, 0], [stats.played, stats.percent, stats.streak, stats.longest]
    assert_equal [0] * 6, stats.spread.values
  end

  def test_totals
    stats = Five::Stats.new({ 1 => saved(3), 2 => saved(3), 3 => LOST, 5 => saved(6), 6 => OPEN }, 6)
    assert_equal [4, 3, 75], [stats.played, stats.won, stats.percent]
    assert_equal({ 1 => 0, 2 => 0, 3 => 2, 4 => 0, 5 => 0, 6 => 1 }, stats.spread)
    assert_equal [1, 2], [stats.streak, stats.longest]
  end

  def test_streaks
    three = { 1 => saved(2), 2 => saved(2), 3 => saved(2) }
    streak = ->(games, today) { Five::Stats.new(games, today).streak }
    assert_equal 3, streak.(three, 3)
    assert_equal 3, streak.(three, 4), "today isn't played yet"
    assert_equal 3, streak.(three.merge(4 => OPEN), 4), "today isn't finished yet"
    assert_equal 0, streak.(three, 5), "missed a day"
    assert_equal 0, streak.(three.merge(4 => LOST), 4), "lost today"
    assert_equal 4, streak.(three.merge(4 => saved(1)).to_a.reverse.to_h, 4), "order in the file doesn't matter"
  end
end
