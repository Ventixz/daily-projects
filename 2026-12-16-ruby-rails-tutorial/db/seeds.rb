# Sample data in the spirit of the tutorial's seeds (which use the faker gem;
# this builds names from small fixed lists instead).
# Run with: bin/rails db:seed   (password for every account: "password")

FIRST = %w[Ada Grace Alan Barbara Edsger Donald Frances Ken Margaret Dennis Radia John].freeze
LAST  = %w[Lovelace Hopper Turing Liskov Dijkstra Knuth Allen Thompson Hamilton Ritchie Perlman Backus].freeze
WORDS = %w[lorem ipsum dolor sit amet consectetur adipiscing elit sed do eiusmod tempor
           incididunt labore dolore magna aliqua enim minim veniam quis nostrud].freeze

now = Time.current
User.create!(name: "Example User", email: "example@railstutorial.org",
             password: "password", password_confirmation: "password",
             admin: true, activated: true, activated_at: now)

99.times do |n|
  name = "#{FIRST[n % FIRST.size]} #{LAST[(n / FIRST.size) % LAST.size]}"
  User.create!(name: name, email: "example-#{n + 1}@railstutorial.org",
               password: "password", password_confirmation: "password",
               activated: true, activated_at: now)
end

rng = Random.new(42)
User.order(:created_at).take(6).each do |user|
  50.times do |i|
    content = WORDS.sample(rng.rand(4..10), random: rng).join(" ").capitalize + "."
    user.microposts.create!(content: content, created_at: now - (i * 37).minutes)
  end
end

users = User.order(:id).to_a
user  = users.first
users[2..50].each  { |followed| user.follow(followed) }
users[3..40].each  { |follower| follower.follow(user) }
