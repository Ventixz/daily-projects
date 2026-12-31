module Five
  # Turns a game into text. Returns strings and prints nothing, so tests can read what a player would see.
  class View
    KEYBOARD = %w[qwertyuiop asdfghjkl zxcvbnm].freeze
    # [text, background] in the 256-colour palette, for grey, yellow and green.
    NORMAL = [[255, 240], [16, 178], [255, 28]].freeze
    # Orange and blue stay apart for people who confuse red, yellow and green.
    CONTRAST = [[255, 240], [16, 117], [16, 208]].freeze
    SQUARES = { false => %w[⬛ 🟨 🟩], true => %w[⬛ 🟦 🟧] }.freeze

    def initialize(colour: true, contrast: false)
      @colour = colour
      @contrast = contrast
    end

    def screen(game, title:, typed: "", message: nil)
      ["", "  #{title}", "", *board(game, typed), "", *keyboard(game.letters), "", "  #{message}"]
    end

    def board(game, typed = "")
      lines = game.rows.map { |row| "  #{row(row)}" }
      unless game.over?
        lines << "  #{typed.ljust(LENGTH, "_").upcase.chars.map { |c| " #{c} " }.join(" ")}"
        lines << "  #{Array.new(LENGTH, " · ").join(" ")}" while game.turns && lines.size < game.turns
      end
      lines
    end

    def row(row)
      row.word.chars.zip(Score.unpack(row.score)).map { |letter, colour| tile(letter, colour) }.join(" ")
    end

    def keyboard(letters)
      KEYBOARD.each_with_index.map do |keys, i|
        "  #{" " * (i * 2)}#{keys.chars.map { |key| letters.key?(key) ? tile(key, letters[key]) : " #{key.upcase} " }.join}"
      end
    end

    def tile(letter, colour)
      letter = letter.upcase
      return [" #{letter.downcase} ", "(#{letter})", "[#{letter}]"][colour] unless @colour

      text, back = (@contrast ? CONTRAST : NORMAL)[colour]
      "\e[1;38;5;#{text};48;5;#{back}m #{letter} \e[0m"
    end

    def share(name, game, hints: 0)
      result = game.won? ? game.rows.size : "X"
      head = "#{name} #{result}#{"/#{game.turns}" if game.turns}#{"*" if game.hard?}"
      head += " (#{hints} hint#{"s" if hints > 1})" if hints.positive?
      [head, "", *game.rows.map { |row| Score.unpack(row.score).map { |c| SQUARES[@contrast][c] }.join }]
    end

    def stats(stats)
      most = [stats.spread.values.max, 1].max
      ["Played #{stats.played}   Won #{stats.percent}%   Streak #{stats.streak}   Longest #{stats.longest}", "",
       *stats.spread.map do |turns, count|
         "#{turns}  #{"█" * (count * 30.0 / most).ceil}#{" " if count.positive?}#{count}"
       end]
    end

    def review(steps)
      ["guess   words left      usual   solver's pick (usual)",
       *steps.map do |s|
         pick = s.better.word == s.word ? "same" : format("%s (%.1f)", s.better.word, s.better.expected)
         format("%s   %4d -> %-4d  %7.1f   %s", s.word, s.before, s.after, s.expected, pick)
       end]
    end
  end
end
