# Used by test_terminal.rb: the real program with a fixed date. ruby play.rb <save file> <arguments>
require_relative "../lib/five"
store = Five::Store.new(ARGV.shift)
exit Five::CLI.new(today: Date.new(2027, 1, 9), store: store).run(ARGV)
