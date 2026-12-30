"use strict";
// The Account page (/account): changing one's own password and, for
// administrators, everyone's accounts: adding and removing them, who else is
// an administrator, and new passwords. Who opens which project is on the
// projects' page. Shared code: common.js.

const enc = encodeURIComponent;
const ROLES = {
  user: ["User", "makes projects, and opens the ones others give access to"],
  admin: ["Administrator", "opens every project, and manages the accounts"],
};
const state = {
  me: null,
  accounts: [],
  removing: null,   // name of the account asking "remove?"
  given: null,      // { name, password }: a new password, shown once
  error: null,      // about the accounts
  own: null,        // { text, ok }: about one's own password
};

async function load() {
  state.me = await ME;
  if (state.me.role === "admin") {
    const { ok, data } = await api("GET", "accounts");
    if (ok) state.accounts = data.accounts;
    else state.error = data.error;
  }
  render();
}

function render() {
  const box = document.getElementById("account");
  if (!state.me.login) {
    box.replaceChildren(el("p", { class: "note" }, "Nobody signs in to this server, so there are no accounts."));
    return;
  }
  const focused = document.activeElement?.id;
  box.replaceChildren(ownPassword(), ...(state.me.role === "admin" ? [everyone()] : []));
  if (focused) document.getElementById(focused)?.focus();
}

function passwordField(id, label, autocomplete) {
  return el("div", { class: "field" }, el("label", { for: id }, label),
    el("input", { id, type: "password", required: true, autocomplete }));
}

function ownPassword() {
  return el("form", { class: "card", onsubmit: changeOwn },
    el("h2", {}, "Your password"),
    el("p", { class: "hint" }, `You're signed in as ${state.me.name} (${ROLES[state.me.role][0].toLowerCase()}). Changing it signs out your other browsers.`),
    state.own ? el("div", { class: `status ${state.own.ok ? "ok" : ""}`, role: state.own.ok ? "status" : "alert" }, state.own.text) : null,
    // For password managers: whose password this is.
    el("input", { type: "text", autocomplete: "username", value: state.me.name, hidden: true, readonly: true }),
    passwordField("current", "Current password", "current-password"),
    passwordField("new", "New password", "new-password"),
    passwordField("again", "New password again", "new-password"),
    el("button", { class: "primary", type: "submit", id: "change-password" }, "Change password"));
}

async function changeOwn(event) {
  event.preventDefault();
  const value = id => document.getElementById(id).value;
  if (value("new") !== value("again")) {
    state.own = { text: "the two new passwords aren't the same" };
  } else {
    const { ok, data } = await api("PUT", "password", { current: value("current"), new: value("new") });
    state.own = ok ? { text: "Password changed.", ok } : { text: data.error };
  }
  render();
}

/** Does something to the accounts, then shows them as they are now. */
async function change(method, path, body, name) {
  const { ok, data } = await api(method, path, body);
  state.error = ok ? null : data.error;
  state.given = ok && data?.password ? { name, password: data.password } : null;
  state.removing = null;
  // One's own account removed, or no longer an administrator's.
  if (ok && name === state.me.name && !data?.password) return location.reload();
  await load();
  return ok;
}

function roleSelect(attrs, value) {
  return el("select", attrs, ...Object.entries(ROLES).map(([id, [label]]) => el("option", { value: id, selected: id === value }, label)));
}

function everyone() {
  return el("section", { class: "card" },
    el("h2", {}, "Accounts"),
    el("ul", { class: "hint roles" }, ...Object.values(ROLES).map(([label, does]) => el("li", {}, el("b", {}, label), ` ${does}`))),
    state.error ? el("div", { class: "status", role: "alert" }, state.error) : null,
    state.given ? el("div", { class: "status ok", role: "status", id: "given" }, `The password for ${state.given.name} is `, el("code", {}, state.given.password),
      ". It's shown only now: pass it on, and they can change it on this page.") : null,
    el("div", { class: "people" }, ...state.accounts.map(person)),
    el("form", { class: "add-person", onsubmit: add },
      el("div", { class: "field" }, el("label", { for: "new-name" }, "New account's name"), el("input", { id: "new-name", required: true, autocomplete: "off", autocapitalize: "off", spellcheck: "false" })),
      el("div", { class: "field" }, el("label", { for: "new-role" }, "Type"), roleSelect({ id: "new-role" }, "user")),
      el("button", { class: "primary", type: "submit", id: "add-account" }, "Add account")));
}

async function add(event) {
  event.preventDefault();
  const name = document.getElementById("new-name").value.trim();
  await change("POST", "accounts", { name, role: document.getElementById("new-role").value }, name);
}

function person(a) {
  const you = a.name === state.me.name;
  const path = `accounts/${enc(a.name)}`;
  return el("div", { class: "person", "data-account": a.name },
    el("span", { class: "name" }, a.name, you ? el("span", { class: "hint" }, " (you)") : null),
    ...(state.removing === a.name ? [
      el("span", { class: "confirm" }, you ? "Remove your own account?" : "Remove this account?"),
      el("button", { class: "danger", onclick: () => change("DELETE", path, null, a.name) }, "Remove"),
      el("button", { onclick: () => { state.removing = null; render(); } }, "Keep"),
    ] : [
      roleSelect({ "aria-label": `Type of ${a.name}'s account`, onchange: e => change("PATCH", path, { role: e.target.value }, a.name) }, a.role),
      you ? null : el("button", { onclick: () => change("POST", `${path}/password`, null, a.name) }, "New password"),
      el("button", { onclick: () => { state.removing = a.name; render(); } }, "Remove…"),
    ]));
}

load();
