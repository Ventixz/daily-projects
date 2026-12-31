module Five
  LENGTH = 5
  TURNS = 6
end

%w[score words game evil solver review store stats view terminal cli].each { |file| require_relative "five/#{file}" }
