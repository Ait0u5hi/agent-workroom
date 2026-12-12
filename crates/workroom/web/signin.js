// The sign-in page: the password goes to /api/signin, and a right one brings the page itself.
"use strict";
const form = document.getElementById("signin");
const error = document.getElementById("error");
form.addEventListener("submit", async (event) => {
  event.preventDefault();
  error.textContent = "";
  const button = form.querySelector("button");
  button.disabled = true;
  try {
    const r = await fetch("/api/signin", {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({ password: document.getElementById("password").value }),
    });
    if (r.ok) {
      location.reload();
      return;
    }
    const body = await r.json().catch(() => ({}));
    error.textContent = body.error || `sign-in failed (${r.status})`;
  } catch (e) {
    error.textContent = `cannot reach Workroom: ${e.message}`;
  } finally {
    button.disabled = false;
  }
});
