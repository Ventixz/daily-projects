require "optparse"

module Five
  class CLI
    Stop = Class.new(StandardError)

    def initialize(input: $stdin, output: $stdout, errors: $stderr, env: ENV, today: Date.today, store: nil)
      @input = input
      @output = output
      @errors = errors
      @env = env
      @today = Words.number(today)
      @store = store || Store.new(Store.default_path(env))
    end

    def run(args)
      options = { colour: @output.tty? && @env["NO_COLOR"].to_s.empty? }
      parser = parser(options)
      command, *rest = parser.parse(args)
      @options = options
      @view = View.new(colour: options[:colour], contrast: options[:contrast] || false)
      return say(parser.help) if options[:help]

      raise Stop, "#{command} takes no #{rest.first.inspect}" if command != "helper" && rest.any?

      case command
      when nil, "play" then daily
      when "practice" then practice
      when "evil" then evil
      when "helper" then helper(rest)
      when "review" then review
      when "share" then say(share_lines(*finished_today))
      when "stats" then say(@view.stats(Stats.new(@store.games, @today)))
      else raise Stop, "Unknown command #{command.inspect}. Try five --help"
      end
      0
    rescue Stop, Store::Problem, OptionParser::ParseError, SystemCallError => e
      return 0 if e.is_a?(Errno::EPIPE)

      @errors.puts "five: #{e.message}"
      1
    end

    private

    def parser(options)
      OptionParser.new do |o|
        o.banner = <<~TEXT
          Guess the five-letter word. Green: right place. Yellow: in the word, wrong place.

            five                      today's puzzle
            five practice             a random word, as often as you like
            five evil                 no word is picked, and the replies dodge you; no turn limit
            five review               how good today's guesses were
            five share                today's squares, to paste somewhere
            five stats                wins and streaks
            five helper crane=.y..g   help with a puzzle you're playing elsewhere (g green, y yellow, . grey)

        TEXT
        o.on("--hard", "hints you've been given must be used") { options[:hard] = true }
        o.on("--contrast", "blue and orange instead of yellow and green") { options[:contrast] = true }
        o.on("--[no-]color", "without: [A] green, (A) yellow, a grey") { |on| options[:colour] = on }
        o.on("-h", "--help") { options[:help] = true }
      end
    end

    def say(lines)
      @output.puts(lines)
      0
    end

    def daily
      raise Stop, "The first puzzle is on #{Words::FIRST_DAY}. Is this computer's date right?" if @today < 1

      saved = @store.games[@today]
      started = saved && saved.guesses.any? # a hint alone doesn't fix the mode
      game = started ? replay(saved) : Game.new(Honest.new(Words.daily(@today)), hard: @options[:hard] || false)
      raise Stop, "Today's puzzle was started without --hard" if @options[:hard] && !game.hard? && !game.over?

      name = "Five #{@today}"
      if game.over?
        say(["", *@view.board(game), "", "  You've already played today. Next puzzle at midnight."])
      else
        play(game, name, hints: saved&.hints || 0) { |hints| @store.save(@today, game, hints: hints) }
        say(["", *@view.stats(Stats.new(@store.games, @today))]) if game.over?
      end
    end

    def replay(saved)
      game = Game.new(Honest.new(saved.answer || Words.daily(@today)), hard: saved.hard)
      saved.guesses.each do |word|
        problem = game.guess(word)
        raise Stop, "Today's saved game doesn't fit the rules (#{word}: #{problem})" if problem
      end
      game
    end

    def practice
      play(Game.new(Honest.new(Words::ANSWERS.sample), hard: @options[:hard] || false), "Five practice")
    end

    def evil
      play(Game.new(Evil.new, hard: @options[:hard] || false, turns: nil), "Five evil")
    end

    # Plays to the end or until the player leaves. The block saves; it gets the number of hints taken.
    def play(game, name, hints: 0)
      save = ->(count) { yield count if block_given? }
      title = "#{name}#{" · hard" if game.hard?}"
      act = lambda do |word|
        if word == "?"
          hints += 1
          save.(hints)
          next hint(game)
        end
        problem = game.guess(word)
        save.(hints) unless problem
        problem
      end
      @input.tty? && @output.tty? ? play_keys(game, title, act) : play_lines(game, act)
      finish(game, name, hints)
    end

    def play_keys(game, title, act)
      typed = +""
      message = "Type a word. Enter to guess, ? for a hint, Esc to leave."
      Terminal.new(@input, @output).open do |terminal|
        until game.over?
          terminal.draw(@view.screen(game, title: title, typed: typed, message: message))
          case key = terminal.key
          when :quit then break
          when :delete then typed.chop!
          when :hint then message = act.("?")
          when :enter
            message = act.(typed)
            typed.clear unless message
          when nil then next
          else typed << key if typed.length < LENGTH
          end
        end
      end
      @output.puts(["", *@view.board(game)]) if game.over?
    end

    # For pipes and scripts: one guess per line.
    def play_lines(game, act)
      until game.over?
        line = @input.gets or break
        word = line.strip.downcase
        next if word.empty?

        message = act.(word)
        @output.puts(message || @view.row(game.rows.last))
      end
    end

    def finish(game, name, hints)
      if game.won?
        say(["", *@view.share(name, game, hints: hints)])
      elsif game.lost?
        say(["", "The word was #{game.answer.upcase}", "", *@view.share(name, game, hints: hints)])
      elsif game.turns.nil?
        say("Given up. It could have been #{game.answer.upcase}.")
      end
    end

    def hint(game)
      possible = Solver.possible(game.rows)
      count = possible.size == 1 ? "1 word fits" : "#{possible.size} words fit"
      "#{count}. Try #{Solver.suggest(game.rows, possible: possible, hard: game.hard?).word.upcase}."
    end

    def helper(args)
      rows = args.map do |arg|
        word, colours = arg.downcase.split("=", 2)
        score = Score.parse(colours.to_s)
        raise Stop, "#{arg.inspect} should look like crane=.y..g" unless score && word.match?(/\A[a-z]{#{LENGTH}}\z/o)

        Row.new(word, score)
      end
      # The other puzzle has its own list, so fall back on every word that can be guessed.
      possible = Solver.possible(rows)
      possible = Solver.possible(rows, Words::GUESSES) if possible.empty?
      raise Stop, "No word I know fits all of that. Check the colours" if possible.empty?

      pick = Solver.suggest(rows, possible: possible, hard: @options[:hard] || false)
      say("#{possible.size} possible: #{possible.first(20).join(" ")}#{" ..." if possible.size > 20}")
      say(format("Try %s (leaves %.1f on average)", pick.word, pick.expected))
    end

    def finished_today
      saved = @store.games[@today]
      raise Stop, "Finish today's puzzle first" unless saved&.finished?

      [replay(saved), saved.hints]
    end

    def share_lines(game, hints) = @view.share("Five #{@today}", game, hints: hints)

    def review
      game, = finished_today
      say(@view.review(Review.of(game.rows, hard: game.hard?)))
    end
  end
end
