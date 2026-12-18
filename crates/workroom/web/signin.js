// The sign-in page. With a page password set, the password goes to /api/signin and a right one brings the page
// itself. With none set yet, the one-time setup link (#setup=CODE, which the browser never sends to a server) lets
// this browser choose it at /api/setup.
"use strict";

// Light or dark as the system is, or as this browser chose on the page: the design system's colours follow the `dark`
// class on <html>.
{
  let choice = null;
  try { choice = localStorage.getItem("workroom.theme"); } catch { /* private mode */ }
  const system = matchMedia("(prefers-color-scheme: dark)");
  const apply = () => document.documentElement.classList.toggle("dark", choice === "dark" || (choice !== "light" && system.matches));
  if (choice === "light" || choice === "dark") document.documentElement.dataset.theme = choice;
  apply();
  system.addEventListener("change", apply);
}

const code = (location.hash.match(/^#setup=([0-9a-f]+)$/) || [])[1] || "";

async function post(path, body, error, button) {
  error.textContent = "";
  button.disabled = true;
  try {
    const r = await fetch(path, {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify(body),
    });
    if (r.ok) {
      // The page offers Sign out in a browser that signed in here: its session cookie is out of the page's reach, and
      // this user's own browser on the machine never signs in. The mark is this browser's, for this address alone.
      try { localStorage.setItem("workroom.signed-in", "1"); } catch { /* private mode: no Sign out offered */ }
      // The code is used up: keep it out of the address bar and the history.
      history.replaceState(null, "", "/");
      location.reload();
      return;
    }
    const answer = await r.json().catch(() => ({}));
    error.textContent = answer.error || `failed (${r.status})`;
  } catch (e) {
    error.textContent = `cannot reach Workroom: ${e.message}`;
  } finally {
    button.disabled = false;
  }
}

const signin = document.getElementById("signin");
signin.addEventListener("submit", (event) => {
  event.preventDefault();
  const typed = document.getElementById("password").value;
  post("/api/signin", { password: typed }, // leak-gate: allow form field name, no secret
    document.getElementById("error"), signin.querySelector("button"));
});

const setup = document.getElementById("setup");
setup.addEventListener("submit", (event) => {
  event.preventDefault();
  const error = document.getElementById("setup-error");
  const password = document.getElementById("new-password").value; // leak-gate: allow form field, no secret
  if (password !== document.getElementById("again").value) {
    error.textContent = "the two passwords differ";
    return;
  }
  post("/api/setup", { code, password }, error, setup.querySelector("button"));
});

function show(part) {
  for (const id of ["signin-part", "setup-part", "waiting-part"]) {
    document.getElementById(id).hidden = id !== part;
  }
  // With a mouse, the cursor waits in the first field. On a touch screen a field that takes the focus by itself pulls the
  // keyboard up over the page before anything is read: the field waits for a tap there.
  const first = document.querySelector(`#${part} input`);
  if (first && matchMedia("(pointer: fine)").matches) first.focus();
}

fetch("/api/signin")
  .then((r) => r.json())
  .then((state) => {
    if (state.password_set) show("signin-part");
    else show(code ? "setup-part" : "waiting-part");
  })
  .catch(() => {});
