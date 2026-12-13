from django.urls import path

from lists import views

urlpatterns = [
    path("new", views.new_list, name="new_list"),
    path("mine/", views.my_lists, name="my_lists"),
    path("<uuid:list_id>/", views.view_list, name="view_list"),
    path("<uuid:list_id>/share", views.share_list, name="share_list"),
]
