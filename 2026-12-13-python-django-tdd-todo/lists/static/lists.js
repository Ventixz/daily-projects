// Once you start typing a new item, the old validation error is out of date:
// hide it and clear the invalid state.
document.addEventListener("input", (event) => {
  const input = event.target;
  if (!input.matches(".item-form input[name=text]")) return;
  const error = document.getElementById("id_text_errors");
  if (error) error.hidden = true;
  input.removeAttribute("aria-invalid");
});
