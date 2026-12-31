module Five
  # Goes back over a game: how far each guess cut down the list, and what the solver would have played.
  module Review
    Step = Data.define(:word, :before, :after, :expected, :better)

    module_function

    def of(rows, hard: false)
      rows.each_with_index.map do |row, i|
        earlier = rows.first(i)
        possible = Solver.possible(earlier)
        Step.new(
          word: row.word,
          before: possible.size,
          after: Solver.possible(rows.first(i + 1)).size,
          expected: Solver.new(possible).measure(row.word).expected,
          better: Solver.suggest(earlier, possible: possible, hard: hard)
        )
      end
    end
  end
end
