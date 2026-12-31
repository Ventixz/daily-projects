require_relative "helper"

class TestWords < Minitest::Test
  Words = Five::Words

  def test_lists
    [Words::ANSWERS, Words::GUESSES].each do |list|
      assert(list.all? { |word| word.match?(/\A[a-z]{5}\z/) })
      assert_equal list.uniq.sort, list
    end
    assert_empty Words::ANSWERS - Words::GUESSES
    assert_empty Words::ANSWERS & File.read(File.join(__dir__, "../tools/not_answers.txt")).split
    assert Words.allowed?("crate")
    refute Words.allowed?("zzzzz")
  end

  def test_days
    assert_equal 1, Words.number(Date.new(2026, 12, 31))
    assert_equal 2, Words.number(Date.new(2027, 1, 1))
    assert_equal 0, Words.number(Date.new(2026, 12, 30))
  end

  def test_every_answer_comes_up_once_before_any_repeats
    count = Words::ANSWERS.size
    days = (1..count).map { |n| Words.daily(n) }
    assert_equal Words::ANSWERS, days.sort
    refute_equal Words::ANSWERS, days
    assert_equal days.first(10), (count + 1..count + 10).map { |n| Words.daily(n) }
  end

  # Fails if the word list or the order changes, because that changes the puzzle for everyone from then on.
  # If it was meant, update the value.
  def test_the_order_is_pinned
    all = (1..Words::ANSWERS.size).map { |n| Words.daily(n) }.join(" ")
    assert_equal "b32be761b367ba26", Digest::SHA256.hexdigest(all)[0, 16]
  end
end
