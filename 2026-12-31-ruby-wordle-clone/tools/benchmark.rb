# Lets the solver play every answer. ruby tools/benchmark.rb [--hard] [first word]
#
# Playing 1,950 games one by one would work out the same positions again and again. All games with the same
# replies so far share the same next guess, so this walks the tree of positions and visits each one once.
require "etc"
require_relative "../lib/five"

hard = !ARGV.delete("--hard").nil?
first = ARGV.first || Five::Solver::OPENING
abort "#{first} is not in the word list" unless Five::Words.allowed?(first)
SOLVER = Five::Solver.new(Five::Words::ANSWERS)

# Returns { turns needed => number of answers }.
walk = lambda do |among, rows, word|
  among.group_by { |i| SOLVER.score(word, i) }.each_with_object(Hash.new(0)) do |(score, group), tally|
    next tally[rows.size + 1] += 1 if score == Five::Score::WIN

    after = rows + [Five::Row.new(word, score)]
    guesses = hard ? Five::Words::GUESSES.select { |w| Five::Hard.problem(w, after).nil? } : Five::Words::GUESSES
    walk.(group, after, SOLVER.best(guesses, among: group).word).each { |turns, count| tally[turns] += count }
  end
end

start = Process.clock_gettime(Process::CLOCK_MONOTONIC)
groups = (0...SOLVER.answers.size).group_by { |i| SOLVER.score(first, i) }.sort_by { |_, group| -group.size }
workers = Etc.nprocessors
# Ruby runs one thread at a time, so the branches are shared out over processes.
pipes = Array.new(workers) do |n|
  reader, writer = IO.pipe
  fork do
    reader.close
    mine = groups.each_with_index.select { |_, i| i % workers == n }.map(&:first)
    writer.write(Marshal.dump(mine.map { |_, group| walk.(group, [], first).to_a }))
    writer.close
  end
  writer.close
  reader
end
tally = pipes.flat_map { |pipe| Marshal.load(pipe.read) }.each_with_object(Hash.new(0)) do |part, sum|
  part.each { |turns, count| sum[turns] += count }
end
Process.waitall

total = tally.values.sum
abort "expected #{SOLVER.answers.size} answers, got #{total}" unless total == SOLVER.answers.size
puts "#{first}#{" (hard mode)" if hard}: #{format("%.3f", tally.sum { |t, c| t * c }.fdiv(total))} guesses on average, " \
     "#{tally.sum { |t, c| t > Five::TURNS ? c : 0 }} of #{total} lost"
tally.sort.each { |turns, count| puts format("%3d  %5d", turns, count) }
puts format("%.0f s on %d processes", Process.clock_gettime(Process::CLOCK_MONOTONIC) - start, workers)
