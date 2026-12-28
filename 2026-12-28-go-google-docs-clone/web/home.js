import { forget, recent } from "./recent.js";

const $ = (id) => document.getElementById(id);

$("new").onclick = async () => {
  $("new").disabled = true;
  try {
    const res = await fetch("/api/docs", { method: "POST" });
    if (!res.ok) throw new Error();
    location.href = `/d/${(await res.json()).id}`;
  } catch {
    $("problem").textContent = "The document couldn't be created. Is the server running?";
    $("new").disabled = false;
  }
};

function show() {
  const docs = recent();
  $("none").hidden = docs.length > 0;
  $("list").replaceChildren(...docs.map((d) => {
    const li = document.createElement("li");
    const a = document.createElement("a");
    a.href = `/d/${d.id}`;
    a.textContent = d.title;
    const when = document.createElement("small");
    when.textContent = `${d.canEdit ? "" : "View only · "}${new Date(d.at).toLocaleString()}`;
    const button = document.createElement("button");
    button.textContent = "Remove";
    button.setAttribute("aria-label", `Remove ${d.title} from this list`);
    button.onclick = () => {
      forget(d.id);
      show();
    };
    li.append(a, when, button);
    return li;
  }));
}
show();
addEventListener("pageshow", show);
