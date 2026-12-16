# A small stand-in for the will_paginate gem the tutorial uses: offset
# pagination with a clamped page number, exposing what the view needs.
module Paginated
  extend ActiveSupport::Concern

  PER_PAGE = 30

  Page = Struct.new(:records, :number, :total_pages, keyword_init: true) do
    include Enumerable
    delegate :each, :empty?, :size, to: :records
    def previous? = number > 1
    def next? = number < total_pages
  end

  private

  def paginate(scope, per_page: PER_PAGE)
    total_pages = [(scope.count.to_f / per_page).ceil, 1].max
    # "?page=abc", "?page=-3" and "?page=99999" all land on a real page
    # instead of an error or an empty list.
    number = params[:page].to_i.clamp(1, total_pages)
    Page.new(records: scope.offset((number - 1) * per_page).limit(per_page).to_a,
             number: number, total_pages: total_pages)
  end
end
