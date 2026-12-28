// There are no accounts, so each browser keeps its own list of documents.

const KEY = "recent";

export function recent() {
  try {
    return JSON.parse(localStorage.getItem(KEY)) ?? [];
  } catch {
    return [];
  }
}

export function remember(id, title, canEdit) {
  const list = recent().filter((d) => d.id !== id);
  list.unshift({ id, title, canEdit, at: Date.now() });
  localStorage.setItem(KEY, JSON.stringify(list.slice(0, 100)));
}

export function forget(id) {
  localStorage.setItem(KEY, JSON.stringify(recent().filter((d) => d.id !== id)));
}
