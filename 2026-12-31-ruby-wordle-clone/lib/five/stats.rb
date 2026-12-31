module Five
  # Totals over finished daily games.
  class Stats
    attr_reader :played, :won, :streak, :longest, :spread

    # today: number of today's puzzle.
    def initialize(games, today)
      finished = games.select { |_, game| game.finished? }
      wins = finished.select { |_, game| game.won? }
      @played = finished.size
      @won = wins.size
      @spread = (1..TURNS).to_h { |turns| [turns, wins.count { |_, game| game.guesses.size == turns }] }

      runs = wins.keys.sort.slice_when { |a, b| b != a + 1 }.to_a
      @longest = runs.map(&:size).max || 0
      # Not having played yet today doesn't end a streak. Having lost today does.
      last = finished.key?(today) ? today : today - 1
      @streak = runs.find { |run| run.include?(last) }&.then { |run| last - run.first + 1 } || 0
    end

    def percent = played.zero? ? 0 : (100.0 * won / played).round
  end
end
