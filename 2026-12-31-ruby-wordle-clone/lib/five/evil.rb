module Five
  # A host that never picks a word. It gives whichever reply leaves the most words possible, so every reply is
  # true of some word, and you win only once a single word is left.
  class Evil
    attr_reader :left

    def initialize(words = Words::ANSWERS) = @left = words

    # Any word still possible will do if the player gives up.
    def answer = left.first

    def reply(guess)
      groups = left.group_by { |word| Score.of(guess, word) }
      # On a tie, the reply that tells the player least: fewest coloured squares, counting green double.
      score, @left = groups.max_by { |score, words| [words.size, -Score.unpack(score).sum, -score] }
      score
    end
  end
end
