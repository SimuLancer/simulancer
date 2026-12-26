"use strict";
// A queue's properties: its capacity and order, giving up, holding parts and picking them up.

/** A queue's capacity: a whole number, or empty for no limit. */
function capacityField(path) {
  const value = getAt(currentTree(), path);
  const error = errorFor(path);
  return el("div", { class: `field${isChanged(path) ? " changed" : ""}${error ? " error" : ""}` },
    el("label", { for: "f-capacity" }, say("Capacity (parts that can wait)"),
      isChanged(path) ? el("button", { class: "reset", onclick: () => resetChange(path), title: "Back to the base model's value" }, "reset") : null),
    el("input", {
      id: "f-capacity", value: value ?? "", placeholder: "no limit", inputmode: "numeric",
      onchange: e => {
        const raw = e.target.value.trim();
        setChange(path, raw === "" ? null : /^\d+$/.test(raw) ? Number(raw) : raw);
      },
    }),
    exposeButton("Capacity", path, value, "no limit"),
    error ? el("div", { class: "message" }, error.message) : null);
}

/** Which part a queue lets go next. */
function queueOrderField(tree, p) {
  const path = `${p}.order`;
  const value = getAt(tree, path);
  const error = errorFor(path);
  const types = typesOf(tree);
  // An attribute, or a formula of attributes and variables (Arena's Search).
  const isAttribute = a => attributesOf(tree).includes(a);
  const ranked = value && typeof value === "object" ? ("lowest" in value ? "lowest" : "highest" in value ? "highest" : null) : null;
  const formula = ranked && !isAttribute(value[ranked]) ? value[ranked] : null;
  const current = !value ? "first_in" : typeof value === "string" ? value
    : formula !== null ? `${ranked}:=` : ranked ? `${ranked}:${value[ranked]}` : "by_type";
  const options = [["first_in", "First in, first out"], ["last_in", "Last in, first out"],
    ...attributesOf(tree).flatMap(a => [[`lowest:${a}`, `Lowest ${a} first`], [`highest:${a}`, `Highest ${a} first`]]),
    ["lowest:=", "Lowest value of a formula first"], ["highest:=", "Highest value of a formula first"],
    ...(types.length > 1 || current === "by_type" ? [["by_type", say("By part type, in this order")]] : [])];
  if (!options.some(([v]) => v === current)) options.push([current, current.replace(":", " ")]);
  const choose = v => {
    const [kind, a] = v.split(":");
    if (a === "=") return setChange(path, { [kind]: formula ?? "" });
    setChange(path, kind === "first_in" ? null : kind === "last_in" ? kind : kind === "by_type" ? { by_type: types } : { [kind]: a });
  };
  const listed = current === "by_type" ? [...value.by_type, ...types.filter(t => !value.by_type.includes(t))] : [];
  return el("div", { class: `field${isChanged(path) ? " changed" : ""}${error ? " error" : ""}` },
    el("label", { for: "f-queue-order" }, say("Which part goes next"),
      isChanged(path) ? el("button", { class: "reset", onclick: () => resetChange(path) }, "reset") : null),
    el("select", { id: "f-queue-order", onchange: e => choose(e.target.value) },
      options.map(([v, text]) => el("option", { value: v, selected: v === current ? true : null }, text))),
    ...orderList(listed, o => setChange(path, { by_type: o })),
    formula !== null ? el("input", { id: "f-queue-order-formula", value: formula, spellcheck: "false", placeholder: "due - now",
      onchange: e => setChange(path, { [ranked]: e.target.value.trim() }) }) : null,
    formula !== null ? el("p", { class: "hint" }, say("Worked out for each part as it joins, from its attributes and the variables. A condition, like rush == 1, puts the parts it holds for first.")) : null,
    error ? el("div", { class: "message" }, error.message) : null);
}

/** With an order that ranks parts, into a server: whether a part ahead takes the server from
 *  one in service (#191), and what the one taken out does when it starts again. */
function preemptField(tree, p, node) {
  const ranks = node.order && typeof node.order === "object";
  if (!ranks || !tree.servers?.[node.to]) return node.preempts ? field("Preempts", `${p}.preempts`) : null;
  return el("div", {},
    el("label", { class: "check" },
      el("input", {
        type: "checkbox", id: "f-queue-preempts", checked: node.preempts ? true : null,
        onchange: e => batch(() => { setChange(`${p}.preempts`, e.target.checked || null); if (!e.target.checked) setChange(`${p}.on_preempt`, null); }),
      }), say(`A part ahead by this order takes ${node.to} from one in service`)),
    node.preempts ? field(say("The part taken out, when it starts again"), `${p}.on_preempt`, "select", ["resume", "restart"]) : null);
}

/** How long a part waits in a queue before giving up: one time (or a
 *  distribution), or one per part type, shown as written. */
function patienceField(tree, p) {
  const path = `${p}.patience`;
  const value = getAt(tree, path);
  const label = say("Gives up after waiting (each part draws its own)");
  if (value && typeof value === "object") {
    return el("div", { class: "field" }, el("label", {}, label),
      el("p", { class: "hint", style: "margin: 0" }, Object.entries(value).map(([k, v]) => `${k}: ${v}`).join(" · ")));
  }
  return el("div", {}, field(label, path, "text", [], "never, e.g. exponential(20 min)"), giveUpField(tree, p));
}

/** Where a part that gives up goes (#317): lost, or another connection from the same object. */
function giveUpField(tree, p) {
  const node = getAt(tree, p);
  const name = p.split(".")[1];
  const siblings = CONNECTIONS.flatMap(s => Object.entries(tree[s] || {}))
    .filter(([n, c]) => n !== name && c?.from === node.from).map(([n]) => n);
  if (!node.patience || (!siblings.length && !node.on_give_up)) return null;
  const path = `${p}.on_give_up`;
  const error = errorFor(path);
  return el("div", { class: `field${isChanged(path) ? " changed" : ""}${error ? " error" : ""}` },
    el("label", { for: "f-on-give-up" }, say("A part that gives up")),
    el("select", { id: "f-on-give-up", onchange: e => setChange(path, e.target.value || null) },
      el("option", { value: "", selected: !node.on_give_up || null }, say("leaves the model (lost)")),
      ...siblings.map(n => el("option", { value: n, selected: n === node.on_give_up || null }, `goes on to ${n}`))),
    error ? el("div", { class: "message" }, error.message) : null);
}

/** Picking parts up from a queue into this one, and dropping them off on
 *  another (#223): a bus and its riders. Only queues, and only when there's
 *  another way in or out for the parts that carry them. */
function carryFields(tree, p, node, inputs, outputs) {
  const queues = Object.keys(tree.queues || {});
  const pickable = inputs.filter(n => queues.includes(n));
  const droppable = outputs.filter(n => queues.includes(n));
  const pick = node.picks_up || null;
  if (!pick && !node.drops_off && (pickable.length === 0 || inputs.length < 2) && (droppable.length === 0 || outputs.length < 2)) return null;
  const pickPath = `${p}.picks_up`, dropPath = `${p}.drops_off`;
  const field = (path, id, label, control, extra) => {
    const error = errorFor(path);
    return el("div", { class: `field${isChanged(path) ? " changed" : ""}${error ? " error" : ""}` },
      el("label", { for: id }, label,
        isChanged(path) ? el("button", { class: "reset", onclick: () => resetChange(path), title: "Back to the base model's value" }, "reset") : null),
      control, extra,
      error ? el("div", { class: "message" }, error.message) : null);
  };
  return el("div", {},
    field(pickPath, "f-picks-up", say("Each part picks up, as it starts"),
      el("div", { class: "row" },
        el("select", { id: "f-picks-up", onchange: e => setChange(pickPath, e.target.value ? { ...(pick || {}), from: e.target.value } : null) },
          el("option", { value: "", selected: !pick || null }, say("— (nothing)")),
          ...pickable.map(n => el("option", { value: n, selected: n === pick?.from || null }, say(`what waits in ${n}`)))),
        pick ? el("input", {
          id: "f-picks-up-to", style: "max-width: 110px", inputmode: "numeric", placeholder: "no limit",
          value: pick.up_to ?? "", "aria-label": say("Up to how many"), title: say("Up to how many"),
          onchange: e => {
            const raw = e.target.value.trim();
            const { up_to: _, ...rest } = pick;
            setChange(pickPath, raw === "" ? rest : { ...rest, up_to: /^\d+$/.test(raw) ? Number(raw) : raw });
          },
        }) : null),
      el("div", { class: "hint" }, say("It takes what's there, up to the number, and carries it on: a bus and its riders. They don't count as its parts here."))),
    field(dropPath, "f-drops-off", say("Drops off what it carries, when done"),
      el("select", { id: "f-drops-off", onchange: e => setChange(dropPath, e.target.value || null) },
        el("option", { value: "", selected: !node.drops_off || null }, say("— (keeps carrying it)")),
        ...droppable.map(n => el("option", { value: n, selected: n === node.drops_off || null }, say(`onto ${n}`))))));
}

/** What keeps a queue's parts: nothing, a signal, or a condition on the variables (Arena's Hold). */
function holdField(tree, p) {
  const path = `${p}.hold`;
  const hold = getAt(tree, path);
  const error = errorFor(path);
  const queueName = p.split(".")[1];
  // Listed in another queue's match: held by it, with no hold of its own.
  const matchedBy = Object.entries(tree.queues || {}).find(([q, v]) => q !== queueName && [].concat(v?.hold?.match ?? []).includes(queueName));
  if (matchedBy && !hold) {
    return el("div", { class: "field" }, el("label", {}, say("Holds parts")),
      el("p", { class: "hint", id: "f-hold-matched-by" }, say(`Until matched: queue ${matchedBy[0]} lets a part go from each of its matched queues together.`)));
  }
  const current = !hold ? "none" : hold.match !== undefined ? "match" : hold.until !== undefined ? "condition" : "signal";
  const otherQueues = Object.keys(tree.queues || {}).filter(q => q !== queueName && !tree.queues[q]?.hold);
  const mode = el("select", {
    id: "f-hold-mode",
    onchange: e => {
      const v = e.target.value;
      if (v === "none") return setChange(path, null);
      if (v === "signal") return setChange(path, { signal: hold?.signal || `release_${queueName}` });
      if (v === "match") return setChange(path, { match: otherQueues.slice(0, 1) });
      setChange(path, { until: hold?.until || (variablesOf(tree)[0] ? `${variablesOf(tree)[0]} > 0` : "") });
    },
  }, [["none", say("No: parts go on as soon as they can")], ["signal", "Until a signal"], ["condition", "Until a condition on the variables"],
    ["match", say("Until matched: a part from each of some queues goes on together")]]
    .map(([v, text]) => el("option", { value: v, selected: v === current || null }, text)));
  const parts = [el("label", { for: "f-hold-mode" }, say("Holds parts"),
    isChanged(path) ? el("button", { class: "reset", onclick: () => resetChange(path) }, "reset") : null), mode];
  if (current === "signal") {
    const senders = signalSenders(tree)[hold.signal] || [];
    const objects = [...Object.keys(tree.sources || {}), ...Object.keys(tree.servers || {}), ...Object.keys(tree.sinks || {})];
    const sectionOf = name => ["sources", "servers", "sinks"].find(s => tree[s] && name in tree[s]);
    parts.push(
      el("div", { class: "params" },
        el("label", { class: "param" }, "Signal",
          el("input", { id: "f-hold-signal", value: hold.signal, spellcheck: "false",
            onchange: e => {
              const next = e.target.value.trim();
              if (!next || next === hold.signal) return renderEditor();
              batch(() => {
                // The objects that sent the old name send the new one.
                for (const name of senders) {
                  const at = `${sectionOf(name)}.${name}.signals`;
                  const list = [...new Set(namesList(getAt(tree, at)).map(n => n === hold.signal ? next : n))];
                  setChange(at, list.length === 1 ? list[0] : list);
                }
                setChange(path, { ...hold, signal: next });
              });
            } })),
        el("label", { class: "param" }, "Each lets go",
          el("input", { id: "f-hold-releases", value: hold.releases ?? "", placeholder: "all waiting",
            onchange: e => {
              const raw = e.target.value.trim();
              const next = { ...hold };
              if (!raw || raw === "all") delete next.releases; else next.releases = /^\d+$/.test(raw) ? Number(raw) : raw;
              setChange(path, next);
            } }))),
      el("label", { for: "f-hold-sender" }, "Sent by"),
      el("select", {
        id: "f-hold-sender",
        onchange: e => batch(() => {
          for (const name of senders) setChange(`${sectionOf(name)}.${name}.signals`, null);
          if (e.target.value) setChange(`${sectionOf(e.target.value)}.${e.target.value}.signals`, hold.signal);
        }),
      }, el("option", { value: "", selected: !senders.length || null }, "nobody yet"),
        ...objects.map(o => el("option", { value: o, selected: senders[0] === o || null }, `${o} (${sectionOf(o).slice(0, -1)})`))),
      el("p", { class: "hint" }, say(senders.length
        ? `Each part that ${senders.map(n => sectionOf(n) === "sinks" ? `reaches ${n}` : sectionOf(n) === "sources" ? `arrives at ${n}` : `finishes at ${n}`).join(" or ")} sends it; the parts waiting then go on, and later ones wait for the next.`
        : "Pick the source, server or sink whose parts send it.")));
  } else if (current === "match") {
    const listed = [].concat(hold.match ?? []);
    const choices = [...new Set([...listed, ...otherQueues])];
    parts.push(
      el("div", { class: "checks", id: "f-hold-match" }, ...choices.map(q => el("label", { class: "check" },
        el("input", { type: "checkbox", "data-match": q, checked: listed.includes(q) || null,
          onchange: e => setChange(path, { ...hold, match: e.target.checked ? [...listed, q] : listed.filter(x => x !== q) }) }), q))),
      el("label", { for: "f-hold-by" }, say("Only parts with the same")),
      el("select", { id: "f-hold-by", onchange: e => { const next = { ...hold }; if (e.target.value) next.by = e.target.value; else delete next.by; setChange(path, next); } },
        el("option", { value: "", selected: !hold.by || null }, say("any parts: the first of each")),
        ...attributesOf(tree).map(a => el("option", { value: a, selected: a === hold.by || null }, a))),
      el("p", { class: "hint" }, say(listed.length
        ? `A part waits here until ${listed.join(" and ")} each have one waiting${hold.by ? ` with the same ${hold.by}` : ""}; then one from each goes on, together (Arena's Match).`
        : "Tick the queues to match with: a part goes on from each when every one has a part waiting.")));
  } else if (current === "condition") {
    parts.push(
      el("input", { id: "f-hold-until", value: hold.until, spellcheck: "false", placeholder: "inside < 5",
        onchange: e => setChange(path, { until: e.target.value.trim() }) }),
      el("p", { class: "hint" }, `Parts wait while it's false. It reads the clock (time_of_day >= 08:00, weekday <= fri), the front part (type == urgent, its attributes)${variablesOf(tree).length ? ` and the variables: ${variablesOf(tree).join(", ")}` : ""}.`));
  }
  if (error) parts.push(el("div", { class: "message" }, error.message));
  return el("div", { class: `field dist${isChanged(path) ? " changed" : ""}${error ? " error" : ""}` }, ...parts);
}

/** The signals an object sends, which held queues wait for: shown once the model holds a queue for one. */
function signalsField(tree, p, when) {
  const awaited = signalsAwaited(tree);
  const sent = namesList(getAt(tree, `${p}.signals`));
  if (!awaited.length && !sent.length) return null;
  const path = `${p}.signals`;
  const error = errorFor(path);
  return el("div", { class: `field${isChanged(path) ? " changed" : ""}${error ? " error" : ""}` },
    el("label", { for: "f-signals" }, `Sends a signal ${when}`,
      isChanged(path) ? el("button", { class: "reset", onclick: () => resetChange(path) }, "reset") : null),
    el("select", {
      id: "f-signals", onchange: e => setChange(path, e.target.value || null),
    }, el("option", { value: "", selected: !sent.length || null }, "none"),
      ...[...new Set([...awaited, ...sent])].map(n => el("option", { value: n, selected: sent[0] === n || null }, n))),
    sent.length > 1 ? el("p", { class: "hint" }, `Also sends ${sent.slice(1).join(", ")} (edit the model file to change those).`) : null,
    error ? el("div", { class: "message" }, error.message) : null);
}

/** The signals held queues wait for. */
const signalsAwaited = tree => [...new Set(Object.values(tree.queues || {}).map(q => q.hold?.signal).filter(Boolean))];
/** Who sends each signal: name -> ["sink shipped", ...]. */
function signalSenders(tree) {
  const out = {};
  for (const section of ["sources", "servers", "sinks"]) {
    for (const [name, node] of Object.entries(tree[section] || {})) {
      for (const signal of namesList(node?.signals)) (out[signal] ||= []).push(name);
    }
  }
  return out;
}
