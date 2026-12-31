require_relative "helper"
require "io/wait"
require "pty"
require "rbconfig"

class TestView < Minitest::Test
  def test_plain
    view = Five::View.new(colour: false)
    game = game("crate", "speed")
    assert_equal ["   s   p  (E)  e   d ", "   M   O   _   _   _ ", *["   ·   ·   ·   ·   · "] * 4], view.board(game, "mo")
    assert_equal "   Q   W  (E) R  ".delete(" "), view.keyboard(game.letters).first.delete(" ")[0, 6]
    assert_equal 6, view.board(game("crate", *%w[moist] * 5)).size
    assert_equal 2, view.board(game("crate", "crane", "crate")).size
    assert_equal 3, view.board(game("crate", "crane", turns: 3)).size
    assert_equal "  [C] [R] [A] [T] [E]", view.board(game("crate", "crate")).last
    assert_equal 8, view.board(game("crate", *%w[moist] * 7, turns: nil)).size
  end

  def test_colours
    tile = ->(colour, **options) { Five::View.new(**options).tile("a", colour)[/48;5;(\d+)/, 1].to_i }
    assert_equal [240, 178, 28], (0..2).map { |c| tile.(c) }
    assert_equal [240, 117, 208], (0..2).map { |c| tile.(c, contrast: true) }
  end

  def test_share
    won = game("crate", "speed", "crate", hard: true)
    assert_equal ["Five 1 2/6* (1 hint)", "", "⬛⬛🟨⬛⬛", "🟩🟩🟩🟩🟩"], Five::View.new.share("Five 1", won, hints: 1)
    assert_equal ["⬛⬛🟦⬛⬛", "🟧🟧🟧🟧🟧"], Five::View.new(contrast: true).share("Five 1", won).last(2)
    assert_equal "Five evil 1", Five::View.new.share("Five evil", game("crate", "crate", turns: nil)).first
  end
end

class TestKeys < Minitest::Test
  def keys(text)
    text = text.b
    [].tap { |keys| keys << Five::Terminal.take(text) until text.empty? }
  end

  def test_keys
    assert_equal ["a", "b", :enter, :enter, :delete, :delete, :hint], keys("aB\r\n\x7f\b?")
    assert_equal [:quit] * 3, keys("\x03") + keys("\x04") + keys("\e")
    # Arrow, F1, Delete, Ctrl-Right: nothing, and above all no letters.
    assert_equal [nil] * 4 + ["x"], keys("\e[A\eOP\e[3~\e[1;5Cx")
    assert_equal [nil] * 4, keys("é1 ")
  end
end

# The real program in a real terminal.
class TestTerminal < Minitest::Test
  ANSWER = Five::Words.daily(10)
  WRONG = (%w[moist bumpy] - [ANSWER]).first

  def setup = @dir = Dir.mktmpdir
  def teardown = FileUtils.remove_entry(@dir)
  def saved = Five::Store.new(File.join(@dir, "games.json")).games

  def play(*args)
    PTY.spawn({ "NO_COLOR" => "1" }, RbConfig.ruby, File.join(__dir__, "play.rb"), File.join(@dir, "games.json"), *args) do |out, input, pid|
      @out, @input, @seen = out, input, +""
      yield pid
      finish
      _, status = Process.wait2(pid)
      assert out.echo?, "typing is visible again"
      assert_includes @seen, "\e[?1049l", "leaves the full-screen view"
      assert_includes @seen, "\e[?25h", "shows the cursor again"
      return status, @seen.b.split("\e[?1049l".b).last.to_s.force_encoding("UTF-8")
    end
  end

  def type(text) = @input.write(text)

  def wait_for(text)
    deadline = Time.now + 20
    until @seen.include?(text)
      flunk "#{text.inspect} never came: #{@seen.inspect}" if Time.now > deadline
      @seen << @out.readpartial(4096).force_encoding("UTF-8") if @out.wait_readable(0.2)
      @seen.scrub! unless @out.ready?
    end
  end

  def finish
    loop { @seen << @out.readpartial(4096).force_encoding("UTF-8") }
  rescue EOFError, Errno::EIO
    nil
  end

  def test_playing_a_game
    status, after = play do
      wait_for "Type a word"
      refute @out.echo?
      type "zzzzz\r"
      wait_for "Not in word list"
      type "\x7f" * 5 + "\e[A" + WRONG[0, 3] + "\r"
      wait_for "Not enough letters"
      type "#{WRONG[3, 2]}qq\r" # letters past the fifth are ignored
      wait_for WRONG.chars.first(1).map { |c| " #{c} " }.join
      type "?"
      wait_for "Try "
      type "#{ANSWER}\r"
    end
    assert status.success?
    assert_includes after, ANSWER.upcase.chars.map { |c| "[#{c}]" }.join(" ")
    assert_includes after, "Five 10 2/6 (1 hint)"
    assert_equal [WRONG, ANSWER], saved[10].guesses
  end

  def test_leaving_keeps_the_game
    status, = play do
      wait_for "Type a word"
      type "#{WRONG}\r"
      wait_for " #{WRONG[0]} "
      type "\e"
    end
    assert status.success?
    assert_equal [WRONG], saved[10].guesses
    refute saved[10].finished?
  end

  def test_being_killed_restores_the_screen
    status, = play do |pid|
      wait_for "Type a word"
      Process.kill("TERM", pid)
    end
    assert_equal Signal.list["TERM"], status.termsig
  end
end
