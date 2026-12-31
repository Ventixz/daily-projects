# Runs every test file in a process of its own, all at once. ruby test/run.rb
require "etc"
require "open3"
require "rbconfig"

files = Dir[File.join(__dir__, "test_*.rb")].sort
queue = Queue.new(files).close
results = Array.new(Etc.nprocessors) do
  Thread.new do
    done = []
    while (file = queue.pop)
      done << [file, *Open3.capture2e(RbConfig.ruby, "-w", file)]
    end
    done
  end
end.flat_map(&:value).sort_by(&:first)

results.each do |file, output, status|
  puts format("%-20s %s", File.basename(file), output[/^\d+ runs.*/] || "crashed")
  puts output if !status.success? || output.include?("warning:")
end
exit results.all? { |_, _, status| status.success? }
