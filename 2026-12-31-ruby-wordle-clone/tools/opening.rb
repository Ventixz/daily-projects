# Ranks first words. ruby tools/opening.rb
require_relative "../lib/five"
start = Process.clock_gettime(Process::CLOCK_MONOTONIC)
solver = Five::Solver.new(Five::Words::ANSWERS)
all = Five::Words::GUESSES.map { |word| solver.measure(word) }
puts format("%d words measured in %.1f s", all.size, Process.clock_gettime(Process::CLOCK_MONOTONIC) - start)
puts "most groups:   " + all.sort_by { |s| [-s.groups, s.expected] }.first(5).map { |s| "#{s.word} #{s.groups}" }.join(", ")
puts "fewest left:   " + all.sort_by(&:expected).first(5).map { |s| format("%s %.1f", s.word, s.expected) }.join(", ")
puts "worst:         " + all.sort_by { |s| -s.expected }.first(3).map { |s| format("%s %.1f", s.word, s.expected) }.join(", ")
