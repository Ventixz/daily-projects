module ApplicationHelper
  BASE_TITLE = "Ruby on Rails Tutorial Sample App".freeze

  def full_title(page_title = "")
    page_title.blank? ? BASE_TITLE : "#{page_title} | #{BASE_TITLE}"
  end

  # Gravatar keys on an MD5 of the lowercased address; the email itself is
  # never sent.
  def gravatar_for(user, size: 80)
    gravatar_id = Digest::MD5.hexdigest(user.email.downcase)
    image_tag("https://secure.gravatar.com/avatar/#{gravatar_id}?s=#{size}&d=identicon",
              alt: user.name, class: "gravatar", width: size, height: size)
  end

  def pagination_links(page)
    return if page.total_pages <= 1

    tag.nav(class: "pagination", aria: { label: "Pages" }) do
      safe_join([
        page.previous? ? link_to("← Previous", url_for(request.query_parameters.merge(page: page.number - 1)), rel: "prev") : tag.span("← Previous", class: "disabled"),
        tag.span("Page #{page.number} of #{page.total_pages}", class: "current"),
        page.next? ? link_to("Next →", url_for(request.query_parameters.merge(page: page.number + 1)), rel: "next") : tag.span("Next →", class: "disabled")
      ], " ")
    end
  end
end
