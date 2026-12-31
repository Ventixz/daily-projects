require "date"
require "digest"

module Five
  # Two lists: words that can be the answer (common ones), and the longer list of words you may guess.
  module Words
    DATA = File.expand_path("../../data", __dir__)
    ANSWERS = File.readlines(File.join(DATA, "answers.txt"), chomp: true).each(&:freeze).freeze
    GUESSES = File.readlines(File.join(DATA, "guesses.txt"), chomp: true).each(&:freeze).freeze
    ALLOWED = GUESSES.to_h { |word| [word, true] }.freeze

    FIRST_DAY = Date.new(2026, 12, 31)

    module_function

    def allowed?(word) = ALLOWED.key?(word)

    # Puzzle 1 is FIRST_DAY.
    def number(date) = (date - FIRST_DAY).to_i + 1

    # Every answer comes up once before any repeats. Sorting by hash gives a shuffled order that is the same on
    # every computer and every Ruby version, which Array#shuffle with a seed doesn't promise.
    def daily(number)
      @order ||= ANSWERS.sort_by { |word| Digest::SHA256.digest("five #{word}") }
      @order[(number - 1) % @order.size]
    end
  end
end
