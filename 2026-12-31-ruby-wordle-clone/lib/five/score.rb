module Five
  # The coloured squares for one guess, packed into a number: square i is worth digit * 3**i.
  # That gives 0..242, so a score can be an array index or be compared in one step.
  module Score
    GREY = 0
    YELLOW = 1
    GREEN = 2
    KINDS = 3**LENGTH
    WIN = KINDS - 1

    module_function

    def of(guess, answer)
      colours = [GREY] * LENGTH
      spare = answer.dup
      # Greens first. They use up letters of the answer, and only what's left can turn a square yellow.
      LENGTH.times do |i|
        next unless guess[i] == answer[i]

        colours[i] = GREEN
        spare[i] = " "
      end
      LENGTH.times do |i|
        next if colours[i] == GREEN || !(found = spare.index(guess[i]))

        colours[i] = YELLOW
        spare[found] = " "
      end
      pack(colours)
    end

    def pack(colours) = colours.each_with_index.sum { |colour, i| colour * 3**i }

    def unpack(score) = Array.new(LENGTH) { |i| score / 3**i % 3 }

    # "g.y.." -> score, or nil if it isn't one.
    def parse(text)
      pack(text.downcase.chars.map { |c| ".yg".index(c) }) if text.match?(/\A[gy.]{#{LENGTH}}\z/io)
    end
  end
end
