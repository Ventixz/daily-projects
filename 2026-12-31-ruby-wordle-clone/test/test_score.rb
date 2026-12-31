require_relative "helper"

class TestScore < Minitest::Test
  def test_repeated_letters
    {
      %w[crate crate] => "ggggg", %w[moist crane] => ".....",
      %w[geese eject] => ".yg..",
      %w[speed abide] => "..y.y", %w[speed erase] => "y.yy.",
      %w[speed steal] => "g.g..", %w[speed crepe] => ".ygy.",
      %w[llama hello] => "yy...", %w[allee apple] => "gy..g"
    }.each { |(guess, answer), expected| assert_equal expected, colours(guess, answer), "#{guess} for #{answer}" }
  end

  # The rule said another way: a letter gets as many coloured squares as guess and answer share, greens
  # included, and the yellows are the leftmost of what isn't green.
  def test_against_the_rule_stated_differently
    random = Random.new(1)
    50_000.times do
      # Few letters, so that repeats are common.
      guess, answer = Array.new(2) { Array.new(5) { "abc"[random.rand(3)] }.join }
      got = colours(guess, answer)
      "abc".each_char do |letter|
        at = (0..4).select { |i| guess[i] == letter }
        green = at.select { |i| answer[i] == letter }
        yellow = (at - green).first([guess.count(letter), answer.count(letter)].min - green.size)
        at.each { |i| assert_equal(green.include?(i) ? "g" : yellow.include?(i) ? "y" : ".", got[i], "#{guess} #{answer}") }
      end
    end
  end

  def test_packing
    assert_equal (0...243).to_a, (0...243).map { |n| Five::Score.pack(Five::Score.unpack(n)) }
    assert_equal Five::Score::WIN, Five::Score.parse("GGGGG")
    assert_equal 1 + 2 * 81, Five::Score.parse("y...g")
    ["", "gggg", "gggggg", "ggggx", "ggggg\n"].each { |text| assert_nil Five::Score.parse(text), text.inspect }
  end
end
