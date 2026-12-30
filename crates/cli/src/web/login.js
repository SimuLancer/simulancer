"use strict";
// The sign-in page (/login): name and password, or, on a server without
// accounts yet, making the first one with the code from the server's log.
// Then on to the page that was asked for (?next=). Shared code: common.js.

const state = { setup: false, error: null, busy: false };

/** The page to go on to: one of this server's, never another site's. */
function next() {
  const home = new URL("./", location.href);
  try {
    const to = new URL(new URLSearchParams(location.search).get("next") || "", home);
    const ours = to.origin === home.origin && to.pathname.startsWith(home.pathname);
    if (ours && to.pathname !== location.pathname) {
      to.hash = to.hash || location.hash;
      return to.href;
    }
  } catch { /* not an address: the projects */ }
  return home.href;
}

function field(id, label, attrs) {
  return el("div", { class: "field" }, el("label", { for: id }, label),
    el("input", { id, name: id, required: true, autocapitalize: "off", spellcheck: "false", ...attrs }));
}

async function submit(event) {
  event.preventDefault();
  if (state.busy) return;
  const value = id => document.getElementById(id).value;
  if (state.setup && value("password") !== value("again")) return fail("the two passwords aren't the same");
  state.busy = true;
  const { ok, data } = await api("POST", state.setup ? "setup" : "login",
    { ...(state.setup ? { code: value("code") } : {}), name: value("name"), password: value("password") })
    .catch(() => ({ ok: false, data: { error: "the server didn't answer: is it running?" } }));
  state.busy = false;
  if (ok) location.replace(next());
  else fail(data.error || "that didn't work");
}

/** Keeps what was typed, and says what's wrong with it. */
function fail(message) {
  const box = document.getElementById("problem");
  box.replaceChildren(el("div", { class: "status", role: "alert" }, message));
}

function render() {
  const setup = state.setup;
  document.getElementById("login").replaceChildren(el("form", { class: "card", onsubmit: submit },
    el("h2", {}, setup ? "Make the first account" : "Sign in"),
    setup ? el("p", { class: "hint" }, "This server has no accounts yet. This one is the administrator's, who adds everyone else's. The code is in the server's log, printed when it started.") : null,
    el("div", { id: "problem" }),
    setup ? field("code", "Code from the server's log", { autocomplete: "off", placeholder: "xxxx-xxxx-xxxx" }) : null,
    field("name", "Name", { autocomplete: "username" }),
    field("password", "Password", { type: "password", autocomplete: setup ? "new-password" : "current-password" }),
    setup ? field("again", "Password again", { type: "password", autocomplete: "new-password" }) : null,
    el("button", { class: "primary", type: "submit", id: "go" }, setup ? "Make the account" : "Sign in"),
    setup ? null : el("p", { class: "hint" }, "Forgot your password? An administrator can give you a new one.")));
  document.getElementById(setup ? "code" : "name").focus();
}

api("GET", "login").then(({ data }) => {
  if (data.signed_in) return location.replace(next());
  state.setup = data.setup;
  render();
  if (data.error) fail(data.error);
});
