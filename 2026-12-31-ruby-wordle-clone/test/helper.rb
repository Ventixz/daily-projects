require "minitest/autorun"
require "stringio"
require "tmpdir"
require_relative "../lib/five"

module Helper
  # "crate", "sauce" -> "y.y.g"
  def colours(guess, answer) = letters(Five::Score.of(guess, answer))
  def letters(score) = Five::Score.unpack(score).map { |c| ".yg"[c] }.join
  def row(word, colours) = Five::Row.new(word, Five::Score.parse(colours))

  def game(answer, *words, **options)
    Five::Game.new(Five::Honest.new(answer), **options).tap do |game|
      words.each { |word| assert_nil game.guess(word), word }
    end
  end
end
Minitest::Test.include(Helper)
