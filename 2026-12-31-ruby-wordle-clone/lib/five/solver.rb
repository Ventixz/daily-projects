module Five
  # Picks guesses that split the possible answers into as many different replies as it can.
  class Solver
    Suggestion = Data.define(:word, :groups, :expected)

    # Best first word. Found by Solver itself (about a second), and stored so that a hint is instant.
    # A test works it out again.
    OPENING = "crate"

    def self.possible(rows, words = Words::ANSWERS)
      words.select { |word| rows.all? { |row| Score.of(row.word, word) == row.score } }
    end

    # Hint for a game in progress. In hard mode only playable words are considered. There always is one, because
    # a word that could be the answer uses every hint.
    def self.suggest(rows, possible: possible(rows), hard: false)
      return if possible.empty?

      guesses = rows.empty? ? [OPENING] : Words::GUESSES
      guesses = guesses.select { |word| Hard.problem(word, rows).nil? } if hard
      new(possible).best(guesses)
    end

    attr_reader :answers

    def initialize(answers)
      @answers = answers
      @everything = (0...answers.size).to_a
      @parts = {}
      @tables = {}
    end

    # The guess with the most groups; ties go to the smaller average group, then to a word that could be the answer.
    # among: positions in answers that are still possible.
    def best(guesses, among: @everything)
      possible = among.map { |i| answers[i] }
      return measure(possible.first, among) if possible.size <= 2

      # Possible answers go first: one that tells all the rest apart can't be beaten, so the search stops there.
      # Any other word that does so is good enough to stop too, once no possible answer has managed it.
      top = nil
      (possible & guesses).each do |word|
        top = better(top, measure(word, among))
        return top if top.groups == among.size
      end
      guesses.each do |word|
        top = better(top, measure(word, among))
        break if top.groups == among.size
      end
      top
    end

    def measure(word, among = @everything)
      sizes = split(word, among)
      squares = groups = 0
      sizes.each do |size|
        next if size.zero?

        groups += 1
        squares += size * size
      end
      # A group of n comes up n times in size and leaves n words. The right guess leaves none to find, but is
      # counted as one here, which keeps the numbers comparable.
      Suggestion.new(word, groups, squares.fdiv(among.size))
    end

    # How many of the words give each of the 243 replies.
    def split(word, among = @everything)
      sizes = Array.new(Score::KINDS, 0)
      a, b, c, d, e = tables(word)
      # Same sum five times over, because this loop is where all the time goes.
      if e
        among.each { |i| sizes[a[i] + b[i] + c[i] + d[i] + e[i]] += 1 }
      elsif d
        among.each { |i| sizes[a[i] + b[i] + c[i] + d[i]] += 1 }
      elsif c
        among.each { |i| sizes[a[i] + b[i] + c[i]] += 1 }
      else
        among.each { |i| sizes[score(word, i)] += 1 }
      end
      sizes
    end

    def score(word, index) = tables(word).sum { |table| table[index] }

    private

    def better(old, new)
      return new if old.nil? || new.groups > old.groups
      return new if new.groups == old.groups && new.expected < old.expected

      old
    end

    # One table per different letter of the word. What a letter adds to the score depends only on where it stands
    # in the guess and on the answer, never on the other letters. So "e in squares 2 and 5" is worked out once for
    # all answers, and every guess with e in just those squares reuses it.
    def tables(word)
      @tables[word] ||= word.chars.uniq.map do |letter|
        squares = (0...LENGTH).select { |i| word[i] == letter }
        @parts[[letter, squares]] ||= begin
          alone = Array.new(LENGTH) { |i| squares.include?(i) ? letter : "-" }.join
          answers.map { |answer| Score.of(alone, answer) }
        end
      end
    end
  end
end
