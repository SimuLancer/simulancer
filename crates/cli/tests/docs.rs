//! The documentation's complete models (YAML blocks that start a model
//! file, in `docs/guides/`, `docs/definitions/` and `docs/objects/`) must load: an example
//! that doesn't work is worse than none.

use std::fs;
use std::path::Path;

#[test]
fn guide_models_load() {
    let docs = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs");
    let mut checked = 0;
    let mut failures = Vec::new();
    let mut pages: Vec<_> = ["guides", "definitions", "objects"]
        .iter()
        .flat_map(|d| fs::read_dir(docs.join(d)).unwrap().flatten())
        .map(|e| e.path())
        .collect();
    pages.sort();
    for page in pages
        .iter()
        .filter(|p| p.extension().is_some_and(|e| e == "md"))
    {
        let text = fs::read_to_string(page).unwrap();
        for block in text.split("```yaml\n").skip(1) {
            let yaml = block.split("```").next().unwrap();
            if !yaml.contains("format: simulancer/0.1") {
                continue;
            }
            checked += 1;
            if let Err(e) = simulancer_model::load_str(yaml) {
                let messages: Vec<String> =
                    e.diagnostics().iter().map(|d| d.message.clone()).collect();
                failures.push(format!("{}: {}", page.display(), messages.join("; ")));
            }
        }
    }
    assert!(
        checked >= 8,
        "found only {checked} models in docs/guides, definitions and objects"
    );
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// The web pages can show another tool's name for each concept (`OTHER_TERMS` in
/// common.js). Each name must be in that tool's comparison page (in any case, bold or not), docs/why/<tool>.md,
/// so the two never say different things.
#[test]
fn other_tools_terms_match_their_pages() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let js = fs::read_to_string(root.join("src/web/common.js")).unwrap();
    let block = js
        .split("const OTHER_TERMS = {")
        .nth(1)
        .and_then(|rest| rest.split("\n};").next())
        .expect("OTHER_TERMS in common.js");
    let mut tool = String::new();
    let mut page = String::new();
    let mut tools = 0;
    let mut missing = Vec::new();
    for line in block.lines() {
        let line = line.trim();
        if let Some(id) = line.strip_suffix(": {") {
            tool = id.trim_matches('"').to_string();
            page = fs::read_to_string(root.join(format!("../../docs/why/{tool}.md")))
                .unwrap_or_else(|_| panic!("no docs/why/{tool}.md for the terms of {tool}"))
                .to_lowercase()
                .replace("**", "");
            tools += 1;
            continue;
        }
        // `key: "value",` pairs: a value is a quoted piece right after a colon (a
        // quoted key, like "part-types", comes before one).
        let pieces: Vec<&str> = line.split('"').collect();
        for (i, value) in pieces.iter().enumerate().skip(1).step_by(2) {
            if !pieces[i - 1].trim_end().ends_with(':') {
                continue;
            }
            for term in value.split(", ") {
                if !page.contains(&term.to_lowercase()) {
                    missing.push(format!("{tool}: \"{term}\""));
                }
            }
        }
    }
    assert!(tools >= 5, "found the terms of only {tools} tools");
    assert!(
        missing.is_empty(),
        "terms not in their docs/why page:\n{}",
        missing.join("\n")
    );
}

/// The ? in the title of each definition's editor on the Modeling page
/// (`DEFINITION_HELP` in doc-links.js) opens that definition's docs page, or a
/// section of one: the page must exist and the section be a heading on it, as
/// MkDocs names it (lower case, words joined by `-`, punctuation dropped).
#[test]
fn definition_help_links_point_at_pages() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let js = fs::read_to_string(root.join("src/web/modeling/doc-links.js")).unwrap();
    let block = js
        .split("const DEFINITION_HELP = {")
        .nth(1)
        .and_then(|rest| rest.split("\n};").next())
        .expect("DEFINITION_HELP in doc-links.js");
    let slug = |heading: &str| {
        let kept: String = heading
            .to_lowercase()
            .chars()
            .filter(|c| c.is_alphanumeric() || *c == ' ' || *c == '-' || *c == '_')
            .collect();
        kept.split_whitespace().collect::<Vec<_>>().join("-")
    };
    let mut links = 0;
    let mut missing = Vec::new();
    for target in block
        .split('"')
        .filter(|p| p.ends_with('/') || p.contains("/#"))
    {
        let (page, anchor) = target.split_once('#').unwrap_or((target, ""));
        let file = root.join(format!("../../docs/{}.md", page.trim_end_matches('/')));
        let Ok(text) = fs::read_to_string(&file) else {
            missing.push(format!("{target}: no {}", file.display()));
            continue;
        };
        let found = anchor.is_empty()
            || text
                .lines()
                .filter_map(|l| l.strip_prefix('#'))
                .any(|h| slug(h.trim_start_matches('#')) == anchor);
        if !found {
            missing.push(format!("{target}: no heading `{anchor}`"));
        }
        links += 1;
    }
    assert!(links >= 10, "found only {links} help links");
    assert!(missing.is_empty(), "help links to nothing: {missing:?}");
}

/// The Modeling page suggests the words formulas use (formulas.js, and the
/// distributions of distributions.js): the ones the model language reads
/// (formula.rs, expr.rs), so a new one isn't left out.
#[test]
fn formulas_suggest_every_word_they_read() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let read = |path: &str| fs::read_to_string(root.join(path)).unwrap();
    let formula = read("../model/src/formula.rs");
    let expr = read("../model/src/expr.rs");
    let js = read("src/web/modeling/formulas.js") + &read("src/web/modeling/distributions.js");
    let quoted = |source: &str, from: &str| -> Vec<String> {
        let block = source.split(from).nth(1).expect(from);
        let block = block.split("];").next().unwrap();
        block
            .split('"')
            .skip(1)
            .step_by(2)
            .map(String::from)
            .collect()
    };
    let mut words = Vec::new();
    for list in ["WORDS", "FUNCTIONS", "TIME_UNITS", "DAYS"] {
        words.extend(quoted(&formula, &format!("const {list}: &[&str] = &[")));
    }
    words.extend(quoted(&expr, "const LISTS: &[&str] = &["));
    // A distribution's name comes right before its parameters.
    let signatures = expr.split("const SIGNATURES").nth(1).unwrap();
    let pieces: Vec<&str> = signatures.split("];").next().unwrap().split('"').collect();
    for pair in pieces[1..].chunks(2) {
        if let [name, after] = pair
            && after.trim_start_matches([',', ' ', '\n']).starts_with("&[")
        {
            words.push((*name).to_string());
        }
    }
    // What formulas read of an object's state.
    let state = formula.split("fn properties(self)").nth(1).unwrap();
    let state = state.split("fn reading").next().unwrap();
    words.extend(state.split('"').skip(1).step_by(2).map(String::from));
    for known in ["now", "weibull", "discrete", "down", "h"] {
        assert!(words.iter().any(|w| w == known), "no {known} in {words:?}");
    }
    let missing: Vec<_> = words
        .iter()
        .filter(|w| !js.contains(&format!(" {w}: ")) && !js.contains(&format!("\"{w}\"")))
        .collect();
    assert!(missing.is_empty(), "not in formulas.js: {missing:?}");
}

/// The format specification lists every measure's name: `expect`, projects and
/// scripts depend on them. Checked against what the pinned examples report.
#[test]
fn the_specification_lists_every_measure() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let page = fs::read_to_string(root.join("docs/format.md")).unwrap();
    let table = page
        .split("## Measure names")
        .nth(1)
        .and_then(|rest| rest.split("\n## ").next())
        .expect("the measure names in docs/format.md");
    let listed: Vec<(&str, Vec<&str>)> = table
        .lines()
        .filter_map(|l| l.strip_prefix("| `")?.split_once("` | "))
        .map(|(object_type, names)| (object_type, names.split('`').skip(1).step_by(2).collect()))
        .collect();
    // `throughput of <type>` is any name that starts like it.
    let matches = |listed: &str, name: &str| match listed.split_once('<') {
        Some((start, _)) => name
            .strip_prefix(start)
            .is_some_and(|rest| !rest.is_empty()),
        None => listed == name,
    };
    let mut checked = 0;
    let mut missing = Vec::new();
    for file in fs::read_dir(root.join("tests/pinned")).unwrap().flatten() {
        let summary: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(file.path()).unwrap()).unwrap();
        for m in summary["measures"].as_array().unwrap() {
            let (object_type, name) = (
                m["object_type"].as_str().unwrap(),
                m["measure"].as_str().unwrap(),
            );
            checked += 1;
            let found = listed
                .iter()
                .any(|(t, names)| *t == object_type && names.iter().any(|n| matches(n, name)));
            if !found {
                missing.push(format!("{object_type}: {name}"));
            }
        }
    }
    assert!(checked > 500, "only {checked} measures in tests/pinned");
    missing.sort();
    missing.dedup();
    assert!(missing.is_empty(), "not in docs/format.md: {missing:?}");
}
