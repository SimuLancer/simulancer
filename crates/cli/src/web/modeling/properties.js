"use strict";
// The properties of what's selected in the diagram.

function panel(tree) {
  if (!state.selected) state.selected = { ...EXPERIMENT };
  const sel = state.selected;
  if (sel.decision !== undefined || sel.results) {
    if (sel.results) return resultsEditor();
    if (state.draft?.decisions[sel.decision]) return decisionEditor(sel.decision);
    state.selected = { ...EXPERIMENT };
    renderSide();
    return panel(tree);
  }
  if (sel.look) {
    const [, title, , editor] = APPEARANCE.find(([id]) => id === sel.look);
    return el("div", { class: "definition" }, el("h3", {}, title, helpLink("models/#layout-files", "Layout files")),
      el("div", { class: "kind" }, "Appearance"), ...editor(tree));
  }
  if (sel.definition) {
    const [, title, , editor] = DEFINITIONS.find(([id]) => id === sel.definition);
    return el("div", { class: "definition" }, el("h3", {}, title(), helpLink(DEFINITION_HELP[sel.definition], title())),
      el("div", { class: "kind" }, "Definition", otherTerm(sel.definition) ? ` · ${otherTerm(sel.definition)}` : ""), editor(tree));
  }
  const node = tree[sel.section]?.[sel.name];
  if (!node) { state.selected = { ...EXPERIMENT }; renderSide(); return panel(tree); }
  const p = `${sel.section}.${sel.name}`;
  const kind = { sources: "Source", servers: "Server", conveyors: "Conveyor", queues: "Queue", transports: "Transport", sinks: "Sink" }[sel.section];
  const header = [el("h3", {}, sel.name, helpLink(OBJECT_HELP[sel.section], `${kind}s`)), el("div", { class: "kind" }, kind, otherTerm(sel.section) ? ` · ${otherTerm(sel.section)}` : ""),
    el("div", { class: "field" },
      el("label", { for: "f-name" }, "Name"),
      el("div", { class: "row" },
        el("input", { id: "f-name", value: sel.name, onchange: e => rename(sel.section, sel.name, e.target.value.trim()) }),
        el("button", { style: "flex: 0", onclick: deleteSelected, title: `Delete ${sel.name}` }, "Delete")))];
  const graph = graphOf(tree);
  if (["sources", "servers", "sinks"].includes(sel.section)) {
    const look = lookOf(graph, state.layout, sel.name);
    header.push(el("div", { class: "field" },
      el("label", { for: "f-drawn" }, "Drawn as"),
      el("select", {
        id: "f-drawn",
        onchange: e => batch(() => { state.layout.drawn[sel.name] = e.target.value; state.layoutChanged = true; }),
      }, ...artChoices(sel.section).map(([k, label]) => el("option", { value: k, selected: k === look.kind || null }, label)))));
  }
  if (CONNECTION_LOOKS[sel.section]) {
    // A connection's look is only a picture: the model doesn't change (#220).
    const look = connectionLook(sel.section, state.layout.lines?.[sel.name])[0];
    header.push(el("div", { class: "field" },
      el("label", { for: "f-drawn-connection" }, "Drawn as"),
      el("select", {
        id: "f-drawn-connection",
        onchange: e => batch(() => { state.layout.lines = { ...state.layout.lines, [sel.name]: e.target.value }; state.layoutChanged = true; }),
      }, ...CONNECTION_LOOKS[sel.section].map(([k, label]) => el("option", { value: k, selected: k === look || null }, label)))));
  }
  if (sel.section === "transports") header.push(roadBends(graph, sel.name));
  const outputs = graph.conveyors.filter(c => c.from === sel.name).map(c => c.name);
  const inputs = graph.conveyors.filter(c => c.to === sel.name).map(c => c.name);
  switch (sel.section) {
    case "sources": {
      const sec = (id, title, opts, ...fields) => section("sources", id, title, opts, ...fields);
      const arrivals = node.restocks ? `restocks ${node.restocks}` : node.arrivals_per_hour?.file ? "by time of day, from a file" : node.arrivals_per_hour ? "by time of day" : node.interarrival;
      return el("div", {}, header,
        sec("arrivals", "Arrivals", { used: true, summary: joined(arrivals, node.schedule) },
          createsField(tree, p),
          arrivalsField(tree, p),
          countField(say("Parts per arrival (e.g. 20, or 20-30)"), `${p}.group`, "1", "f-group"),
          scheduleField(tree, `${p}.schedule`, "Parts arrive")),
        sec("flow", "Flow", { used: !!(node.when_blocked || node.output?.rule), summary: joined(node.when_blocked && `when full: ${node.when_blocked}`, ruleName("out", node.output)) },
          field("When the conveyor is full", `${p}.when_blocked`, "select", ["wait", "drop"]),
          outputRule(tree, p, outputs)),
        attributesSection("sources", node, setsField(tree, p, say("on each new part")), signalsField(tree, p, say("as each part arrives"))),
        costSection(p, [["per_part", say(node.restocks ? "Each part delivered" : "Each part that arrives")],
          ...(node.restocks ? [["per_order", "Each order placed"]] : [])]));
    }
    case "servers": {
      const sec = (id, title, opts, ...fields) => section("servers", id, title, opts, ...fields);
      const time = node.process_time;
      const capacity = node.capacity && typeof node.capacity === "object" ? "capacity by time of day" : maxCapacity(node.capacity, tree) > 1 ? `capacity ${node.capacity}` : "";
      const works = node.assembles ? say(`makes ${node.makes}`) : node.batch ? `batches of ${node.batch}` : capacity;
      const units = { ...node.needs };
      for (const [r, n] of Object.entries(node.takes || {})) units[r] = (numberOf(units[r], tree) || 0) + (numberOf(n, tree) ?? 1);
      const failureCount = (node.failures || []).length;
      // A pickup queue isn't one of its inputs, nor a drop-off queue an output (#223).
      const ins = inputs.filter(n => n !== node.picks_up?.from);
      const outs = outputs.filter(n => n !== node.drops_off);
      return el("div", {}, header,
        sec("process", "Process", { used: true, summary: joined(works, time && typeof time === "object" ? say("time by part type") : time) },
          kindField(tree, p),
          capacityByTimeField({ path: `${p}.capacity`, label: say("Capacity (parts at once)"),
            placeholder: node.batch ? `${node.batch} (one batch)` : "1 (default)", fixedOnly: !!node.batch,
            hint: say("Outside these periods it takes no new parts; one in process when its slot closes is finished first.") }),
          processTime(tree, p),
          valueAddedField(p, node),
          changeoverField(tree, p),
          splitField(tree, p)),
        sec("resources", "Resources", { used: Object.keys(units).length > 0 || !!node.gives_back?.length,
          summary: joined(...Object.entries(units).map(([r, n]) => n > 1 ? `${r} ×${n}` : r), node.gives_back?.length && `gives back ${node.gives_back.join(", ")}`) },
          needsField(tree, p),
          needsField(tree, p, "takes"),
          givesBackField(tree, p)),
        sec("availability", "Availability", { used: !!node.schedule || failureCount > 0,
          summary: joined(node.schedule, failureCount && `${failureCount} failure${failureCount === 1 ? "" : "s"}`) },
          scheduleField(tree, `${p}.schedule`, "Works"),
          failures(tree, p)),
        sec("flow", "Flow", { used: !!(node.input?.rule || node.output?.rule || node.picks_up || node.drops_off),
          summary: joined(ruleName("in", node.input), ruleName("out", node.output),
            node.picks_up?.from && `picks up from ${node.picks_up.from}`, node.drops_off && `drops off on ${node.drops_off}`) },
          inputRule(tree, p, ins),
          outputRule(tree, p, outs),
          carryFields(tree, p, node, inputs, outputs)),
        attributesSection("servers", node, setsField(tree, p, say("when a part is done, before it leaves")), signalsField(tree, p, say("when a part is done"))),
        costSection(p, timeRates(tree, node, node.batch ? "each batch" : "each slot")),
        energySection(tree, p, node, node.batch ? "each batch" : "each slot"));
    }
    case "conveyors": {
      // A belt (length, speed, spacing), or a path with only a travel time.
      const path = node.travel_time != null;
      const toPath = () => batch(() => {
        for (const k of ["length", "speed", "spacing", "type"]) setChange(`${p}.${k}`, null);
        setChange(`${p}.travel_time`, "1 min");
      });
      const toBelt = () => batch(() => {
        setChange(`${p}.travel_time`, null);
        setChange(`${p}.length`, "10 m"); setChange(`${p}.speed`, "0.5 m/s"); setChange(`${p}.spacing`, "1 m");
      });
      return el("div", {}, header,
        el("p", { class: "hint", style: "margin: 0 0 12px" }, `${node.from} → ${node.to}`),
        ...(path
          ? [field("Travel time", `${p}.travel_time`),
             el("p", { class: "hint", style: "margin: 0 0 8px" }, say("Any number of parts on it at once, with no spacing.")),
             el("button", { class: "link", id: "f-conveyor-belt", style: "padding: 0 0 8px", onclick: toBelt }, "Make it a belt (length, speed, spacing)")]
          : [field("Length", `${p}.length`), field("Speed", `${p}.speed`), field(say("Spacing between parts"), `${p}.spacing`),
             el("button", { class: "link", id: "f-conveyor-path", style: "padding: 0 0 8px", onclick: toPath }, say("Only a travel time instead (no room limit)"))]),
        costSection(p, [["per_hour", "Per hour, running"], ["per_part_hour", say("Per hour, each part on it")]]));
    }
    case "transports":
      return el("div", {}, header,
        el("p", { class: "hint", style: "margin: 0 0 12px" }, say(`${node.from} → ${node.to}. A vehicle fetches each part, loads it, carries it and unloads it.`)),
        carriedByField(tree, p),
        field("Distance", `${p}.distance`),
        capacityField(`${p}.capacity`),
        field(say("Target wait for pickup (for a service level)"), `${p}.target_wait`, "text", [], "none, e.g. 5 min"));
    case "queues":
      return el("div", {}, header,
        el("p", { class: "hint", style: "margin: 0 0 12px" }, say(`${node.from} → ${node.to}. Parts wait here in line, with no travel time.`)),
        capacityField(`${p}.capacity`),
        queueOrderField(tree, p),
        preemptField(tree, p, node),
        field("Target wait (for a service level)", `${p}.target_wait`, "text", [], "none, e.g. 5 min"),
        patienceField(tree, p),
        holdField(tree, p),
        countField(say("Starts with (parts in it at the start)"), `${p}.starts_with`, "none", "f-starts-with"),
        costSection(p, [["per_part_hour", say("Per hour, each part waiting")]]));
    default: {
      const sets = setsField(tree, p, say("as each part arrives"), true);
      const signals = signalsField(tree, p, say("as each part arrives"));
      return el("div", {}, header, sets || signals
        ? el("div", {}, el("p", { class: "hint" }, say("Sinks take every part.")), sets, signals)
        : el("p", { class: "hint" }, say("Sinks take every part; there's nothing to set.")));
    }
  }
}
