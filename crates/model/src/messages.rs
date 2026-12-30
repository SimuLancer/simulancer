//! Messages for mistakes in a model's shape, in the model's terms. The YAML
//! reader's own messages ("invalid u32", "expected mapping start") describe
//! its internals; these say which key is wrong and how to write it.

/// The reader's message, rewritten where it's one of the common shapes, with
/// the key and value at `line`:`column` (1-based) read from the source.
pub(crate) fn friendlier(source: &str, at: Option<(u64, u64)>, message: &str) -> String {
    let (key, value) = at.map_or((None, None), |(line, column)| {
        key_and_value(source, line, column)
    });
    let key_name = key.as_deref().unwrap_or("this value");
    let shown = value.as_deref().unwrap_or("");

    if let Some(kind) = message.strip_prefix("invalid ").filter(|k| is_integer(k)) {
        let why = if shown.starts_with('-') {
            " It can't be negative."
        } else if shown.contains('.') {
            " It can't have decimals."
        } else {
            ""
        };
        let example = if kind.starts_with('u') { "`30`" } else { "`3`" };
        return format!("`{key_name}` must be a whole number, like {example}, not `{shown}`.{why}");
    }
    if message == "expected mapping start" {
        return if shown.starts_with('[') {
            format!(
                "`{key_name}` holds named entries (`{key_name}: {{ a: {{ ... }} }}`, or one per line below it), not a list"
            )
        } else {
            format!(
                "`{key_name}` needs its settings under it (`{key_name}: {{ ... }}`, or indented lines below it), not `{shown}`. If `{key_name}` belongs to the entry above, indent it as much as the lines above it"
            )
        };
    }
    if matches!(
        message,
        "expected string scalar"
            | "expected string key for externally tagged enum"
            | "externally tagged enum expected scalar or mapping"
    ) {
        return format!("`{key_name}` takes one value here, not a list or a map");
    }
    if message == "data did not match any variant of untagged enum Scalar" {
        let name = key.map_or("this".to_string(), |k| format!("`{k}`"));
        return format!("{name} takes a number, or a text like `5 min`, not a list or a map");
    }
    if message == "expected sequence start" {
        return format!("`{key_name}` takes a list here, like `[a, b]`, not `{shown}`");
    }
    if message == "invalid boolean (true or false expected)" {
        return format!("`{key_name}` takes `true` or `false`, not `{shown}`");
    }
    if let Some((found, expected)) = message
        .strip_prefix("invalid type: ")
        .and_then(|rest| rest.split_once(", expected "))
        && let Some(found) = found_value(found)
    {
        // The position is sometimes the key's and sometimes the value's, so
        // the key isn't named: the line is shown under the message.
        return format!("this takes {expected}, not {found}");
    }
    if let Some((name, expected)) = message
        .strip_prefix("unknown variant `")
        .and_then(|rest| rest.split_once("`, expected "))
    {
        let options: Vec<&str> = expected
            .strip_prefix("one of ")
            .unwrap_or(expected)
            .split([',', ' '])
            .map(|o| o.trim_matches('`'))
            .filter(|o| !o.is_empty() && *o != "or")
            .collect();
        let hint = did_you_mean(name, &options)
            .map_or(String::new(), |close| format!(" Did you mean `{close}`?"));
        let options: Vec<String> = options.iter().map(|o| format!("`{o}`")).collect();
        return format!(
            "`{name}` isn't an option here: it takes {}.{hint}",
            options.join(", ")
        );
    }
    if let Some(field) = message
        .strip_prefix("missing field `")
        .and_then(|rest| rest.strip_suffix('`'))
    {
        return missing(field);
    }
    if message.starts_with("tabs disallowed") {
        return "a tab is used for indentation here: YAML indents with spaces only".into();
    }
    if let Some(rest) = message.strip_prefix("duplicate mapping key: ") {
        let name = rest.split_whitespace().next().unwrap_or(rest);
        return format!("`{name}` is written twice at this level: keep one");
    }
    if message.starts_with("invalid trailing content after") {
        return "check the quotes on this line: a text that starts with `\"` must end with `\"` before the next `,` or `}`".into();
    }
    if let Some(rest) = message.strip_prefix("unknown field `")
        && let Some((name, expected)) = rest.split_once("`, expected one of ")
    {
        let options: Vec<&str> = expected.split(", ").collect();
        if let Some(close) = did_you_mean(name, &options) {
            return format!(
                "unknown field `{name}`: did you mean `{close}`? (expected one of {expected})"
            );
        }
        let keys: Vec<String> = options.iter().map(|o| format!("`{o}`")).collect();
        // Small settings whose keys don't say how they're written.
        let example = match options.as_slice() {
            ["one", "many"] => ", like `parts: { one: customer, many: customers }`",
            _ => "",
        };
        return format!(
            "`{name}` isn't a setting here: it takes {}{example}",
            keys.join(", ")
        );
    }
    message.to_string()
}

/// What the reader found where it expected something else, as a person would
/// say it: a kind (`map`), or a kind and a value (``integer `5` ``, `string "a"`).
fn found_value(found: &str) -> Option<String> {
    match found {
        "map" => return Some("named settings".into()),
        "sequence" => return Some("a list".into()),
        "unit value" | "Option value" => return Some("an empty value".into()),
        _ => {}
    }
    let value = ["integer ", "floating point ", "boolean ", "string "]
        .iter()
        .find_map(|kind| found.strip_prefix(kind))?;
    Some(format!("`{}`", value.trim_matches(['`', '"'])))
}

fn is_integer(kind: &str) -> bool {
    matches!(
        kind,
        "u8" | "u16" | "u32" | "u64" | "usize" | "i8" | "i16" | "i32" | "i64" | "isize"
    )
}

/// A required key that's missing, with how to write it.
fn missing(field: &str) -> String {
    let example = match field {
        "format" => Some("`format: simulancer/1` as the model's first line"),
        "name" => Some("`name: my-line` near the top of the model"),
        "experiment" => Some(
            "an `experiment:` section, like `experiment: { replications: 30, warmup: \"8 h\", run_length: \"5 d\" }`",
        ),
        "replications" => Some("`replications: 30` in `experiment`"),
        "run_length" => Some(
            "`run_length: \"5 d\"` in `experiment`: how long each replication runs after the warm-up",
        ),
        _ => None,
    };
    match example {
        Some(example) => format!("`{field}` is missing: add {example}"),
        None => format!("`{field}` is missing here, and it's required"),
    }
}

/// The key on `line` before `column`, and the value that starts at `column`.
fn key_and_value(source: &str, line: u64, column: u64) -> (Option<String>, Option<String>) {
    let Some(text) = source.lines().nth(line.saturating_sub(1) as usize) else {
        return (None, None);
    };
    let chars: Vec<char> = text.chars().collect();
    let at = (column.saturating_sub(1) as usize).min(chars.len());
    let before: String = chars[..at].iter().collect();
    let before = before.trim_end().strip_suffix(':').map(str::trim_end);
    let key = before.and_then(|b| {
        let start = b
            .rfind(|c: char| !(c.is_alphanumeric() || c == '_' || c == '-' || c == '.'))
            .map_or(0, |i| i + 1);
        let key = &b[start..];
        (!key.is_empty()).then(|| key.to_string())
    });
    let rest: String = chars[at..].iter().collect();
    let value = if rest.starts_with('[') {
        rest.find(']')
            .map_or(rest.clone(), |end| rest[..=end].to_string())
    } else if let Some(quoted) = rest.strip_prefix('"') {
        quoted
            .find('"')
            .map_or(rest.clone(), |end| rest[..end + 2].to_string())
    } else {
        rest.split([',', '}', ']', '#'])
            .next()
            .unwrap_or("")
            .trim()
            .to_string()
    };
    (key, (!value.is_empty()).then_some(value))
}

/// The candidate a misspelled name most likely meant: within two edits (one
/// for short names), and nearer than any other.
pub(crate) fn did_you_mean<'a>(name: &str, candidates: &[&'a str]) -> Option<&'a str> {
    let most = if name.chars().count() <= 4 { 1 } else { 2 };
    candidates
        .iter()
        .map(|c| (edits(name, c), *c))
        .filter(|(d, c)| *d > 0 && *d <= most && *c != name)
        .min_by_key(|(d, _)| *d)
        .map(|(_, c)| c)
}

/// Levenshtein distance, with a swap of two neighbors counting as one edit.
fn edits(a: &str, b: &str) -> usize {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let mut d = vec![vec![0usize; b.len() + 1]; a.len() + 1];
    for (i, row) in d.iter_mut().enumerate() {
        row[0] = i;
    }
    for (j, cell) in d[0].iter_mut().enumerate() {
        *cell = j;
    }
    for i in 1..=a.len() {
        for j in 1..=b.len() {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            d[i][j] = (d[i - 1][j] + 1)
                .min(d[i][j - 1] + 1)
                .min(d[i - 1][j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                d[i][j] = d[i][j].min(d[i - 2][j - 2] + 1);
            }
        }
    }
    d[a.len()][b.len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn suggests_the_nearest_name() {
        assert_eq!(did_you_mean("dnoe", &["done", "arrivals"]), Some("done"));
        assert_eq!(
            did_you_mean("interarival", &["creates", "interarrival"]),
            Some("interarrival")
        );
        assert_eq!(did_you_mean("lathe", &["lathe", "mill"]), None);
        assert_eq!(did_you_mean("press", &["arrivals", "shipping"]), None);
        assert_eq!(did_you_mean("q2", &["q1", "q3"]), Some("q1"));
    }

    #[test]
    fn rewrites_the_common_shapes() {
        let source = "experiment: { replications: ten, run_length: \"1 d\" }\nsources: [ a ]\n";
        assert_eq!(
            friendlier(source, Some((1, 29)), "invalid u32"),
            "`replications` must be a whole number, like `30`, not `ten`."
        );
        assert!(
            friendlier("capacity: -3\n", Some((1, 11)), "invalid u32")
                .ends_with("It can't be negative.")
        );
        assert!(
            friendlier(source, Some((2, 10)), "expected mapping start")
                .starts_with("`sources` holds named entries")
        );
        let indented = "sources:\n  a:\n   creates: part\n  interarrival: \"exponential(1 min)\"\n";
        let m = friendlier(indented, Some((4, 17)), "expected mapping start");
        assert!(
            m.contains("`interarrival` needs its settings under it") && m.contains("indent it"),
            "{m}"
        );
        assert!(
            friendlier("", None, "missing field `experiment`")
                .contains("add an `experiment:` section")
        );
        assert!(
            friendlier(
                "",
                None,
                "unknown field `capasity`, expected one of capacity, process_time"
            )
            .starts_with("unknown field `capasity`: did you mean `capacity`?")
        );
        assert_eq!(
            friendlier("", None, "unknown field `part`, expected one of one, many"),
            "`part` isn't a setting here: it takes `one`, `many`, like `parts: { one: customer, many: customers }`"
        );
        assert_eq!(friendlier("", None, "something else"), "something else");
    }

    #[test]
    fn rewrites_the_wrong_kind_of_value() {
        let scalar = "data did not match any variant of untagged enum Scalar";
        assert_eq!(
            friendlier("capacity: { a: 1 }\n", Some((1, 11)), scalar),
            "`capacity` takes a number, or a text like `5 min`, not a list or a map"
        );
        assert_eq!(
            friendlier("  - - 9.6 min\n", Some((1, 5)), scalar),
            "this takes a number, or a text like `5 min`, not a list or a map"
        );
        assert_eq!(
            friendlier("days: mon\n", Some((1, 7)), "expected sequence start"),
            "`days` takes a list here, like `[a, b]`, not `mon`"
        );
        assert_eq!(
            friendlier(
                "a: b\n",
                Some((1, 4)),
                "invalid boolean (true or false expected)"
            ),
            "`a` takes `true` or `false`, not `b`"
        );
        for (raw, better) in [
            (
                "invalid type: string \"patient\", expected a whole number, or `{ part_type: count }`",
                "this takes a whole number, or `{ part_type: count }`, not `patient`",
            ),
            (
                "invalid type: integer `12`, expected a name, or a list of names",
                "this takes a name, or a list of names, not `12`",
            ),
            (
                "invalid type: map, expected a time, or a map of part types to times",
                "this takes a time, or a map of part types to times, not named settings",
            ),
            (
                "unknown variant `part`, expected one of busy_time, clock_time, parts",
                "`part` isn't an option here: it takes `busy_time`, `clock_time`, `parts`. Did you mean `parts`?",
            ),
            (
                "unknown variant `now`, expected `resume` or `restart`",
                "`now` isn't an option here: it takes `resume`, `restart`.",
            ),
        ] {
            assert_eq!(friendlier("", None, raw), better);
        }
    }
}
