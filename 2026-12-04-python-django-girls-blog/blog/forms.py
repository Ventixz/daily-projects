from django import forms

from .models import Comment, Post


class PostForm(forms.ModelForm):
    class Meta:
        model = Post
        fields = ("title", "text")
        widgets = {"text": forms.Textarea(attrs={"rows": 12})}

    def clean_title(self):
        title = self.cleaned_data["title"].strip()
        if not title:
            raise forms.ValidationError("A title can't be only spaces.")
        return title


class CommentForm(forms.ModelForm):
    class Meta:
        model = Comment
        fields = ("author", "text")
        labels = {"author": "Your name", "text": "Comment"}
        widgets = {"text": forms.Textarea(attrs={"rows": 4})}
