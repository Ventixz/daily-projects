require "fileutils"
require "json"

module Five
  # Remembers daily games. Only guesses are kept: colours and statistics are worked out from them again, so they
  # can't disagree with each other. The answer is added when a game ends, so old games survive a new word list.
  class Store
    Problem = Class.new(StandardError)
    Saved = Data.define(:guesses, :hard, :hints, :answer) do
      def finished? = !answer.nil?
      def won? = finished? && guesses.last == answer
    end

    def self.default_path(env = ENV)
      base = env["XDG_STATE_HOME"].to_s
      base = File.join(Dir.home, ".local", "state") unless base.start_with?("/")
      File.join(base, "five", "games.json")
    end

    attr_reader :path

    def initialize(path) = @path = path

    # { puzzle number => Saved }
    def games
      return {} unless File.exist?(path)

      data = JSON.parse(File.read(path, encoding: "UTF-8"))
      raise Problem, "#{path} isn't a Five save file" unless data.is_a?(Hash) && data["games"].is_a?(Hash)
      raise Problem, "#{path} was written by a newer version of Five" unless data["version"] == 1

      data["games"].to_h { |number, game| [Integer(number, 10), read(game)] }
    rescue JSON::ParserError, ArgumentError, TypeError
      raise Problem, "#{path} is damaged. Fix it, or move it away to start fresh"
    end

    def save(number, game, hints: 0)
      FileUtils.mkdir_p(File.dirname(path))
      File.open("#{path}.lock", File::RDWR | File::CREAT, 0o600) do |lock|
        lock.flock(File::LOCK_EX)
        games = self.games
        # With the same puzzle open in two windows, the one that is behind must not undo the other.
        before = games[number]&.guesses || []
        raise Problem, "This puzzle was also played in another window" unless game.words.first(before.size) == before

        games[number] = Saved.new(game.words, game.hard?, hints, game.over? ? game.answer : nil)
        write(games)
      end
    end

    private

    def read(game)
      guesses = game.fetch("guesses")
      good = guesses.is_a?(Array) && guesses.size.between?(0, TURNS) && guesses.all? { |g| word?(g) }
      good &&= game["hints"].is_a?(Integer) && (game["answer"].nil? || (word?(game["answer"]) && guesses.any?))
      raise ArgumentError unless good

      Saved.new(guesses, game["hard"] == true, game["hints"], game["answer"])
    rescue KeyError, NoMethodError
      raise ArgumentError
    end

    def word?(value) = value.is_a?(String) && value.match?(/\A[a-z]{#{LENGTH}}\z/o)

    # Written beside the real file and moved into place, so a crash leaves the old file or the new one, never half.
    def write(games)
      temporary = "#{path}.new"
      File.open(temporary, "w", 0o600) do |file|
        file.write(JSON.pretty_generate("version" => 1, "games" => games.transform_values(&:to_h)), "\n")
        file.fsync
      end
      File.rename(temporary, path)
    end
  end
end
