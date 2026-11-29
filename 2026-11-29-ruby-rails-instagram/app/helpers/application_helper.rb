module ApplicationHelper
  CAPTION_TOKEN = Regexp.union(Post::HASHTAG, Post::MENTION)

  # Turns "Sunset at the pier #sunset with @ada" into HTML with the hashtag
  # and mention linked. Line breaks are kept by CSS (white-space: pre-line). Every piece of user text goes through the escaping
  # in safe_join / link_to, so a caption of "<script>" stays inert text; we
  # never build an HTML string by hand and call html_safe on it.
  def format_caption(text)
    return "" if text.blank?

    parts = []
    last = 0
    text.to_s.scan(CAPTION_TOKEN) do
      match = Regexp.last_match
      parts << text[last...match.begin(0)]
      parts << if match[1]
        link_to("##{match[1]}", tag_path(match[1].downcase), class: "hashtag")
      else
        link_to("@#{match[2]}", user_profile_path(match[2].downcase), class: "mention")
      end
      last = match.end(0)
    end
    parts << text[last..]
    safe_join(parts)
  end

  def avatar_for(user, size: 32)
    if user.avatar.attached? && user.avatar.blob.persisted?
      image_tag user.avatar.variant(:small), alt: "", class: "avatar", width: size, height: size
    else
      tag.span(user.username.first.upcase, class: "avatar avatar--initial",
               style: "width:#{size}px;height:#{size}px;line-height:#{size}px")
    end
  end

  def pluralize_count(count, word)
    "#{number_with_delimiter(count)} #{count == 1 ? word : word.pluralize}"
  end
end
