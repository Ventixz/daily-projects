require "io/console"

module Five
  # Keys in, frames out. Always puts the terminal back the way it was.
  class Terminal
    def initialize(input, output)
      @input = input
      @output = output
      @waiting = +""
    end

    def open
      # A kill or a closed window becomes an exception, so that the ensure below still runs.
      old = %w[TERM HUP].to_h { |signal| [signal, trap(signal) { raise SignalException, signal }] }
      @output.write("\e[?1049h\e[?25l")
      @input.raw { yield self }
    ensure
      @output.write("\e[?25h\e[?1049l")
      @output.flush
      old&.each { |signal, handler| trap(signal, handler || "DEFAULT") }
    end

    # Raw mode needs \r\n. Lines are overwritten and then cleared to the end, which flickers less than clearing first.
    def draw(lines)
      @output.write("\e[H", lines.map { |line| "#{line}\e[K" }.join("\r\n"), "\e[J")
      @output.flush
    end

    # A letter, :enter, :delete, :hint or :quit.
    def key
      loop do
        @waiting << @input.readpartial(1024) if @waiting.empty?
        key = self.class.take(@waiting)
        return key if key
      end
    rescue EOFError, Errno::EIO
      :quit
    end

    # Removes one key press from the front of the text. nil means it was one that does nothing here.
    def self.take(text)
      # Arrow keys and the like arrive as Escape and then letters, which must not be typed into the guess.
      if text.slice!(/\A\e(\[[0-?]*[ -\/]*[@-~]|O.)/n)
        nil
      else
        case char = text.slice!(0)
        when /[a-z]/i then char.downcase
        when "\r", "\n" then :enter
        when "\x7f", "\b" then :delete
        when "?" then :hint
        when "\e", "\x03", "\x04" then :quit
        end
      end
    end
  end
end
