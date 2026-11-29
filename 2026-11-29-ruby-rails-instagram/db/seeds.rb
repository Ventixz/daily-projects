# Demo data: `bin/rails db:seed`. Photos are generated with libvips (already a
# dependency for variants), so the repo does not ship binary sample images.
require "vips"

def gradient(width, height, from, to)
  ramp = Vips::Image.xyz(width, height)[0] / (width - 1).to_f
  bands = from.zip(to).map { |a, b| ramp * (b - a) + a }
  bands.first.bandjoin(bands.drop(1)).cast(:uchar).write_to_buffer(".jpg[Q=85]")
end

users = {
  "ada"   => "Poetical science. Counting engines.",
  "grace" => "It's easier to ask forgiveness than permission.",
  "linus" => nil
}.to_h do |name, bio|
  user = User.find_or_create_by!(username: name) do |u|
    u.email_address = "#{name}@example.com"
    u.password = "password123"
    u.bio = bio
  end
  [name, user]
end

photos = [
  ["ada",   [255, 94, 58],  [255, 205, 2],   "Golden hour over the harbour #sunset #golden_hour"],
  ["grace", [10, 40, 120],  [0, 180, 200],   "Low tide this morning. #sea #calm\nShot for @ada"],
  ["linus", [40, 120, 40],  [200, 230, 120], "Moss on the old wall #green #macro"],
  ["ada",   [90, 20, 120],  [240, 80, 160],  "Neon after rain #city #sunset"],
  ["grace", [30, 30, 30],   [200, 200, 200], "Fog rolling in #monochrome"],
  ["linus", [255, 140, 0],  [120, 20, 20],   "Autumn, again #autumn #leaves"]
]

if Post.none?
  photos.each_with_index do |(name, from, to, caption), i|
    post = users[name].posts.create!(caption: caption,
      image: { io: StringIO.new(gradient(900, 900, from, to)), filename: "seed-#{i}.jpg" })
    users.values.reject { |u| u == users[name] }.first(i % 3).each { |u| post.likes.create!(user: u) }
  end
  Post.first.comments.create!(user: users["grace"], body: "That light!")
  Post.first.comments.create!(user: users["linus"], body: "Where is this?")
end

puts "Seeded #{User.count} users and #{Post.count} posts. Sign in as ada@example.com / password123."
