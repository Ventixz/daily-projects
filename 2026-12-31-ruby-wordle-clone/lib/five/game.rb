module Five
  Row = Data.define(:word, :score)

  # A host that has picked its word and sticks to it. Evil is the other kind.
  class Honest
    def initialize(answer) = @answer = answer
    attr_reader :answer

    def reply(guess) = Score.of(guess, @answer)
  end

  # The rules. Knows nothing about screens or files.
  class Game
    attr_reader :rows, :turns

    # turns: nil means no limit.
    def initialize(host, hard: false, turns: TURNS)
      @host = host
      @hard = hard
      @turns = turns
      @rows = []
    end

    def hard? = @hard
    def words = rows.map(&:word)
    def answer = @host.answer
    def won? = !rows.empty? && rows.last.score == Score::WIN
    def lost? = !won? && !turns.nil? && rows.size >= turns
    def over? = won? || lost?

    # Plays the word and returns nil, or returns why it can't be played. A refused word costs no turn.
    def guess(word)
      problem = problem_with(word)
      return problem if problem

      @rows << Row.new(word.dup.freeze, @host.reply(word)) # a copy: the caller may go on typing into its string
      nil
    end

    def problem_with(word)
      return "The game is over" if over?
      return "Not enough letters" if word.length < LENGTH
      return "Not in word list" unless Words.allowed?(word)

      Hard.problem(word, rows) if hard?
    end

    # What the keyboard shows: the best colour each letter has had.
    def letters
      rows.each_with_object({}) do |row, best|
        row.word.chars.zip(Score.unpack(row.score)) { |letter, colour| best[letter] = [best[letter] || 0, colour].max }
      end
    end
  end

  # Hard mode: hints you've been given must be used. A yellow letter may stay in the same square, as in the
  # original game, so this is not the same as "the guess could be the answer".
  module Hard
    ORDINALS = %w[1st 2nd 3rd 4th 5th].freeze

    module_function

    def problem(word, rows)
      rows.each do |row|
        colours = Score.unpack(row.score)
        colours.each_with_index do |colour, i|
          if colour == Score::GREEN && word[i] != row.word[i]
            return "#{ORDINALS[i]} letter must be #{row.word[i].upcase}"
          end
        end
        # Counted, not just present: two hinted Es mean the next guess needs two.
        hinted = row.word.chars.zip(colours).reject { |_, colour| colour == Score::GREY }.map(&:first).tally
        hinted.each do |letter, count|
          next if word.count(letter) >= count

          return "Guess must contain #{"#{count} × " if count > 1}#{letter.upcase}"
        end
      end
      nil
    end
  end
end
