# Seed the practice forum with synthetic content (written for PrediQ, free to publish).
# Loaded inside the discourse container by setup.ps1; safe to rerun.
SiteSetting.login_required = false
SiteSetting.max_new_accounts_per_registration_ip = 0
SiteSetting.min_topic_title_length = 5
SiteSetting.min_post_length = 5
SiteSetting.min_first_post_length = 5
SiteSetting.rate_limit_create_topic = 0
SiteSetting.rate_limit_create_post = 0
SiteSetting.max_topics_per_day = 1000
SiteSetting.max_replies_in_first_day = 1000

def member(name)
  User.find_by(username: name) || User.create!(
    username: name, name: name.capitalize, email: "#{name}@example.test",
    password: SecureRandom.hex(16), active: true, approved: true, trust_level: 2
  )
end
users = %w[ada brook casey devon emery finley gray harper].map { |n| member(n) }
admin = User.find_by(username: "admin")

categories = {
  "Getting Started" => ["How do I reset my password?", "Where do I find my order history?", "Is there a mobile app?", "Changing the display language", "How do notifications work?"],
  "Puzzle Strategy" => ["Best opening moves for sliding puzzles", "Color sort: when to use the empty tube", "Cross math grids get hard after level 40", "Number chains: plan from the end", "Do hints reduce your score?"],
  "Bug Reports" => ["Sound stops after resuming the game", "Level 112 will not load", "Leaderboard shows the wrong name", "Crash when rotating the tablet", "Progress lost after update"],
  "Feature Requests" => ["Dark mode for the puzzle board", "Daily challenge archive", "Undo more than one move", "Colorblind friendly palettes", "Share a solved grid as an image"],
  "Off Topic" => ["What are you playing this week?", "Favorite board games", "Show your desk setup", "Books about puzzles", "Weekend plans thread"],
}
replies = ["Same here, thanks for asking.", "This worked for me after a restart.", "Can you share which version you are on?", "Great idea, I would use this every day.", "I wrote a longer guide about this last month.", "Following this topic."]

categories.each_with_index do |(name, titles), ci|
  category = Category.find_by(name: name) || Category.create!(name: name, user: admin, color: %w[0088CC BF1E2E 3AB54A F7941D 652D90][ci], text_color: "FFFFFF")
  titles.each_with_index do |title, ti|
    next if Topic.exists?(title: title)
    author = users[(ci + ti) % users.size]
    post = PostCreator.create!(author, title: title, raw: "#{title}\n\nI have been wondering about this for a while. Any advice from people who have been here longer?", category: category.id, skip_validations: true)
    ((ci + ti) % 4 + 1).times do |ri|
      PostCreator.create!(users[(ci + ti + ri + 1) % users.size], topic_id: post.topic_id, raw: replies[(ci * 5 + ti + ri) % replies.size], skip_validations: true)
    end
  end
end
# Sitemaps are normally rebuilt by a scheduled job; build them now.
Jobs::RegenerateSitemaps.new.execute({})
puts "categories: #{Category.count}, topics: #{Topic.where(archetype: 'regular').count}, posts: #{Post.count}"
