# Builds data/answers.txt and data/guesses.txt from SCOWL, as packaged in the npm module wordlist-english 1.2.1:
#   npm pack wordlist-english@1.2.1 && tar xzf wordlist-english-1.2.1.tgz
#   ruby tools/make_lists.rb package
require "json"

source = ARGV.fetch(0) { abort "usage: ruby tools/make_lists.rb <unpacked wordlist-english folder>" }

# SCOWL sorts words into sizes: 10 is everyday English, 70 is what a large dictionary has.
load = lambda do |sizes, dialects|
  dialects.product(sizes).flat_map do |dialect, size|
    file = File.join(source, "#{dialect}-words-#{size}.json")
    File.exist?(file) ? JSON.parse(File.read(file)) : []
  end.uniq
end
five = ->(word) { word.match?(/\A[a-z]{5}\z/) }

common = load.([10, 20, 35], %w[english american])
known = common.to_h { |word| [word, true] }

# "Cats" and "baked" make poor answers: people feel cheated by a word that is only another word's ending.
inflected = lambda do |word|
  case word
  when /ss\z/ then false
  when /ies\z|ied\z/ then known["#{word[0, 2]}y"] || known[word[0, 4]]
  when /s\z/ then known[word[0, 4]] || (word.end_with?("es") && known[word[0, 3]])
  when /ed\z/ then known[word[0, 3]] || known[word[0, 4]]
  end
end

unwanted = File.read(File.join(__dir__, "not_answers.txt")).split
answers = common.select(&five).reject(&inflected) - unwanted
guesses = load.([10, 20, 35, 40, 50, 55, 60, 70], %w[english american british canadian australian]).select(&five)

{ "answers.txt" => answers, "guesses.txt" => guesses }.each do |name, words|
  File.write(File.join(__dir__, "..", "data", name), words.uniq.sort.join("\n") + "\n")
  puts "#{name}: #{words.uniq.size} words"
end
