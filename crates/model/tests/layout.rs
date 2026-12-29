use simulancer_model::{LOOKS, Model, load_layout, load_str};

const MODEL: &str = include_str!("../../../examples/conveyor-line.yaml");
const LAYOUT: &str = include_str!("../../../examples/conveyor-line.layout.yaml");

fn model() -> Model {
    load_str(MODEL).unwrap()
}

/// The warehouse template, with the data file it reads.
fn warehouse() -> Model {
    struct OrderSizes;
    impl simulancer_model::DataFiles for OrderSizes {
        fn read(&self, path: &str) -> Result<String, String> {
            match path {
                "data/order_sizes.csv" => Ok(include_str!(
                    "../../../examples/templates/warehouse/data/order_sizes.csv"
                )
                .to_string()),
                _ => Err(format!("no data file `{path}`")),
            }
        }
    }
    simulancer_model::load_with_data(
        include_str!("../../../examples/templates/warehouse/model.yaml"),
        &OrderSizes,
    )
    .unwrap()
}

fn errors(layout: &str) -> Vec<String> {
    match load_layout(layout, &model()) {
        Ok(_) => panic!("expected the layout to be rejected"),
        Err(err) => err
            .diagnostics()
            .iter()
            .map(|d| d.message.clone())
            .collect(),
    }
}

fn replace(source: &str, from: &str, to: &str) -> String {
    assert!(source.contains(from), "test bug: `{from}` not in layout");
    source.replacen(from, to, 1)
}

#[test]
fn example_layout_matches_its_model() {
    let (layout, warnings) = load_layout(LAYOUT, &model()).unwrap();
    assert!(warnings.is_empty(), "{warnings:?}");
    let names: Vec<&str> = layout.objects.iter().map(|o| o.name.as_str()).collect();
    assert_eq!(names, ["arrivals", "lathe", "mill", "shipping"]);
    assert_eq!(layout.objects[1].model.as_deref(), Some("lathe"));
    let c2 = &layout.conveyors[1];
    assert_eq!(c2.path.len(), 3);
    assert!((c2.path_length() - 8.0).abs() < 1e-9);
}

#[test]
fn a_layout_says_its_format() {
    let line = "format: simulancer-layout/0.1\n";
    let missing = errors(&replace(LAYOUT, line, ""));
    assert_eq!(
        missing,
        ["`format` is missing: add `format: simulancer-layout/0.1` as the layout's first line"]
    );
    let newer = errors(&replace(LAYOUT, line, "format: simulancer-layout/9\n"));
    assert_eq!(
        newer,
        [
            "unsupported layout format `simulancer-layout/9` (this version reads `simulancer-layout/0.1`)"
        ]
    );
}

#[test]
fn units_scale_positions() {
    let layout = replace(LAYOUT, "units: m", "units: cm");
    let (layout, warnings) = load_layout(&layout, &model()).unwrap();
    assert_eq!(layout.objects[1].position, [0.135, 0.0, 0.0]);
    // Every conveyor is now 100× shorter than in the model.
    assert_eq!(warnings.len(), 3);
    assert!(
        warnings[0]
            .message
            .contains("drawn 0.12 m long but is 12.00 m")
    );
}

#[test]
fn missing_and_unknown_names() {
    // The model's `mill` has no position: an error. The layout's `mil`
    // alone would only be left out (see below).
    let errors = errors(&replace(LAYOUT, "  mill: ", "  mil: "));
    assert!(
        errors.iter().any(|e| e.contains("no position for `mill`")),
        "{errors:?}"
    );
}

#[test]
fn objects_the_model_lacks_are_left_out() {
    // A scenario that removes the mill (c2 now goes to shipping, c3 is gone)
    // still draws with the base model's layout (#314).
    let mill = MODEL.find("  mill:\n").unwrap();
    let conveyors = MODEL.find("conveyors:\n").unwrap();
    let c3 = MODEL.find("  c3:\n").unwrap();
    let sinks = MODEL.find("sinks:\n").unwrap();
    let without = format!(
        "{}{}{}",
        &MODEL[..mill],
        MODEL[conveyors..c3].replace("to: mill", "to: shipping"),
        &MODEL[sinks..]
    );
    let model = load_str(&without).unwrap();
    let (placed, warnings) = load_layout(LAYOUT, &model).unwrap();
    let names: Vec<&str> = placed.objects.iter().map(|o| o.name.as_str()).collect();
    assert_eq!(names, ["arrivals", "lathe", "shipping"]);
    let said = |text: &str| warnings.iter().any(|w| w.message.contains(text));
    assert!(
        said("`mill` isn't a source, server or sink in the model; it's left out"),
        "{warnings:?}"
    );
    assert!(
        said("`c3` isn't a conveyor in the model; it's left out"),
        "{warnings:?}"
    );
}

#[test]
fn conveyor_listed_as_object() {
    let layout = replace(
        LAYOUT,
        "objects:",
        "objects:\n  c1: { position: [0, 0, 0] }",
    );
    let errors = errors(&layout);
    assert!(
        errors.iter().any(|e| e.contains("it's a conveyor")),
        "{errors:?}"
    );
}

#[test]
fn bad_paths_and_points() {
    let short = replace(
        LAYOUT,
        "c3: { path: [[21, 0, 5], [21, 0, 11]] }",
        "c3: { path: [[21, 0, 5]] }",
    );
    assert!(errors(&short)[0].contains("at least two points"));

    let flat = replace(LAYOUT, "position: [0, 0, 0]", "position: [0, 0]");
    assert!(errors(&flat)[0].contains("three numbers"));

    let repeated = replace(
        LAYOUT,
        "[[21, 0, 5], [21, 0, 11]]",
        "[[21, 0, 5], [21, 0, 5], [21, 0, 11]]",
    );
    assert!(errors(&repeated)[0].contains("two identical points"));
}

#[test]
fn unknown_keys_are_rejected() {
    let layout = replace(LAYOUT, "units: m", "unit: m");
    assert!(errors(&layout)[0].contains("unknown field `unit`"));
}

#[test]
fn looks_that_dont_fit_are_warnings() {
    // Not a look at all, and a look sources can't have: both drawn as the default.
    let layout = replace(LAYOUT, "model: lathe", "model: robot");
    let layout = replace(
        &layout,
        "arrivals: { position: [0, 0, 0], model: dock }",
        "arrivals: { position: [0, 0, 0], model: bin }",
    );
    let (placed, warnings) = load_layout(&layout, &model()).unwrap();
    let messages: Vec<&str> = warnings.iter().map(|w| w.message.as_str()).collect();
    assert_eq!(messages.len(), 2, "{messages:?}");
    assert!(messages.iter().any(|m| m.starts_with("`lathe` can't be drawn as `robot`; it will look like a machine. A server can be drawn as: machine, lathe")), "{messages:?}");
    assert!(messages.iter().any(|m| m.starts_with("`arrivals` can't be drawn as `bin`; it will look like a dock. A source can be drawn as: dock, door, generic")), "{messages:?}");
    assert!(
        warnings.iter().all(|w| w.position.is_some()),
        "warnings point at the value"
    );
    // The value is kept as written.
    assert_eq!(placed.objects[1].model.as_deref(), Some("robot"));
}

#[test]
fn older_look_names_are_read() {
    let layout = replace(LAYOUT, "model: lathe", "model: machine_small");
    let (_, warnings) = load_layout(&layout, &model()).unwrap();
    assert!(warnings.is_empty(), "{warnings:?}");
}

#[test]
fn looks_match_what_the_pages_draw() {
    // Every look the layout accepts is drawn by the web pages, for the same kinds of object.
    let art = include_str!("../../cli/src/web/art.js");
    let drawn: Vec<(String, String)> = art
        .lines()
        .zip(art.lines().skip(1))
        .filter_map(|(line, next)| {
            let name = line.strip_prefix("    ")?.strip_suffix(": {")?;
            let both = format!("{line} {next}");
            let sections = both.split("sections: [").nth(1)?.split(']').next()?;
            Some((name.to_string(), sections.replace(['"', ' '], "")))
        })
        .collect();
    let looks: Vec<(String, String)> = LOOKS
        .iter()
        .map(|(name, sections)| (name.to_string(), sections.join(",")))
        .collect();
    assert_eq!(drawn, looks);
}

#[test]
fn fleets_say_what_their_vehicles_look_like() {
    let model = warehouse();
    let layout = include_str!("../../../examples/templates/warehouse/model.layout.yaml");
    let (placed, warnings) = load_layout(layout, &model).unwrap();
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(placed.vehicles.len(), 1);
    assert_eq!(
        (
            placed.vehicles[0].name.as_str(),
            placed.vehicles[0].model.as_str()
        ),
        ("forklifts", "forklift")
    );

    // A look vehicles can't have, and a fleet the model doesn't have: warnings.
    let layout = replace(
        layout,
        "forklifts: { model: forklift }",
        "forklifts: { model: lathe }\n  tuggers: { model: agv }",
    );
    let (placed, warnings) = load_layout(&layout, &model).unwrap();
    let messages: Vec<&str> = warnings.iter().map(|w| w.message.as_str()).collect();
    assert_eq!(messages.len(), 2, "{messages:?}");
    assert!(messages.iter().any(|m| m.starts_with("`forklifts` can't be drawn as `lathe`; its vehicles will look like a forklift. A fleet of vehicles can be drawn as: forklift, agv, pallet_jack, tugger, truck")), "{messages:?}");
    assert!(
        messages
            .iter()
            .any(|m| m.starts_with("`tuggers` isn't a fleet of vehicles in the model")),
        "{messages:?}"
    );
    assert_eq!(placed.vehicles.len(), 1, "the unknown fleet is left out");
}

/// The bank template's model, which reads data files from its folder.
fn bank() -> Model {
    struct Folder;
    impl simulancer_model::DataFiles for Folder {
        fn read(&self, path: &str) -> Result<String, String> {
            let dir = concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../examples/templates/bank-branch/"
            );
            std::fs::read_to_string(format!("{dir}{path}")).map_err(|e| e.to_string())
        }
    }
    simulancer_model::load_with_data(
        include_str!("../../../examples/templates/bank-branch/model.yaml"),
        &Folder,
    )
    .unwrap()
}

#[test]
fn part_types_say_what_their_parts_look_like() {
    let model = bank();
    let layout = include_str!("../../../examples/templates/bank-branch/model.layout.yaml");
    let (placed, warnings) = load_layout(layout, &model).unwrap();
    assert!(warnings.is_empty(), "{warnings:?}");
    let looks: Vec<(&str, &str)> = placed
        .entities
        .iter()
        .map(|t| (t.name.as_str(), t.model.as_str()))
        .collect();
    assert_eq!(
        looks,
        [
            ("withdrawal", "person"),
            ("deposit", "person"),
            ("bill_payment", "person"),
            ("account_opening", "person"),
            ("loan", "person"),
            ("lunch_break", "person")
        ]
    );

    // A look parts can't have, and a part type the model doesn't have: warnings.
    let layout = replace(
        layout,
        "loan:            { model: person }",
        "loan:            { model: forklift }\n  walk_in: { model: person }",
    );
    let (placed, warnings) = load_layout(&layout, &model).unwrap();
    let messages: Vec<&str> = warnings.iter().map(|w| w.message.as_str()).collect();
    assert_eq!(messages.len(), 2, "{messages:?}");
    assert!(
        messages.iter().any(|m| m.starts_with(
            "`loan` can't be drawn as `forklift`; its parts will look like a box. A part type can be drawn as: box, pallet, person, car"
        )),
        "{messages:?}"
    );
    assert!(
        messages
            .iter()
            .any(|m| m.starts_with("`walk_in` isn't a part type in the model")),
        "{messages:?}"
    );
    assert_eq!(placed.entities.len(), 6, "the unknown type is left out");
}

#[test]
fn resources_drawn_as_people_wait_where_the_layout_says() {
    let model = bank();
    let layout = include_str!("../../../examples/templates/bank-branch/model.layout.yaml");
    let (placed, warnings) = load_layout(layout, &model).unwrap();
    assert!(warnings.is_empty(), "{warnings:?}");
    let crews: Vec<(&str, [f64; 3], Option<&str>)> = placed
        .resources
        .iter()
        .map(|r| (r.name.as_str(), r.position, r.model.as_deref()))
        .collect();
    assert_eq!(
        crews,
        [
            ("teller", [19.0, 0.0, -8.0], Some("clerk")),
            ("advisor", [15.0, 0.0, 11.0], Some("clerk"))
        ]
    );

    // A look people can't have, and a resource the model doesn't have:
    // warnings. A position that isn't three numbers: an error.
    let layout = replace(
        layout,
        "advisor: { position: [15, 0, 11], model: clerk }",
        "advisor: { position: [15, 0, 11], model: forklift }\n  guard: { position: [0, 0, 0] }",
    );
    let (placed, warnings) = load_layout(&layout, &model).unwrap();
    let messages: Vec<&str> = warnings.iter().map(|w| w.message.as_str()).collect();
    assert_eq!(messages.len(), 2, "{messages:?}");
    assert!(messages.iter().any(|m| m.starts_with("`advisor` can't be drawn as `forklift`; its units will look like a worker. A resource can be drawn as: worker, clerk")), "{messages:?}");
    assert!(
        messages
            .iter()
            .any(|m| m.starts_with("`guard` isn't a resource in the model")),
        "{messages:?}"
    );
    assert_eq!(
        placed.resources.len(),
        2,
        "the unknown resource is left out"
    );
    let layout = replace(&layout, "[19, 0, -8]", "[19, -8]");
    assert!(load_layout(&layout, &model).is_err());
}

#[test]
fn connections_are_drawn_as_their_kind_allows() {
    let roller = replace(
        LAYOUT,
        "units: m",
        "units: m\nconnections:\n  c1: { model: roller }",
    );
    let (layout, warnings) = load_layout(&roller, &model()).unwrap();
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(layout.connections.len(), 1);
    assert_eq!(
        (
            layout.connections[0].name.as_str(),
            layout.connections[0].model.as_str()
        ),
        ("c1", "roller")
    );
    // A road is a transport's look, not a conveyor's: a warning, and a belt.
    let road = replace(
        LAYOUT,
        "units: m",
        "units: m\nconnections:\n  c1: { model: road }\n  nowhere: { model: belt }",
    );
    let (layout, warnings) = load_layout(&road, &model()).unwrap();
    assert!(layout.connections.is_empty());
    let messages: Vec<&str> = warnings.iter().map(|w| w.message.as_str()).collect();
    assert!(
        messages
            .iter()
            .any(|m| m.contains("conveyor `c1` can't be drawn as `road` (it can be belt, roller)")),
        "{messages:?}"
    );
    assert!(
        messages
            .iter()
            .any(|m| m.contains("`nowhere` isn't a conveyor, queue or transport")),
        "{messages:?}"
    );
}

#[test]
fn the_floor_is_one_of_its_looks() {
    let (layout, _) = load_layout(LAYOUT, &model()).unwrap();
    assert_eq!(layout.floor, None, "plain without a floor");
    for look in ["concrete", "tiles", "epoxy"] {
        let source = replace(
            LAYOUT,
            "units: m",
            &format!("units: m\nfloor: {{ model: {look} }}"),
        );
        let (layout, warnings) = load_layout(&source, &model()).unwrap();
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(layout.floor.as_deref(), Some(look));
    }
    let plain = replace(LAYOUT, "units: m", "units: m\nfloor: { model: plain }");
    assert_eq!(load_layout(&plain, &model()).unwrap().0.floor, None);
    let marble = replace(LAYOUT, "units: m", "units: m\nfloor: { model: marble }");
    let (layout, warnings) = load_layout(&marble, &model()).unwrap();
    assert_eq!(layout.floor, None);
    assert!(
        warnings[0].message.contains("can't be drawn as `marble`"),
        "{warnings:?}"
    );
}

#[test]
fn a_floor_plan_image_behind_the_drawing() {
    let plan = replace(
        LAYOUT,
        "units: m",
        "units: m\nbackground: { image: plan.png, position: [-3, -5], width: 30 }",
    );
    let (layout, warnings) = load_layout(&plan, &model()).unwrap();
    assert!(warnings.is_empty(), "{warnings:?}");
    let b = layout.background.unwrap();
    assert_eq!(
        (b.image.as_str(), b.position, b.width, b.opacity),
        ("plan.png", [-3.0, -5.0], 30.0, 0.5)
    );
    // In centimeters, like everything else in the layout.
    let cm = replace(
        LAYOUT,
        "units: m",
        "units: cm\nbackground: { image: plan.png, position: [0, 0], width: 3000, opacity: 0.3 }",
    );
    let b = load_layout(&cm, &model()).unwrap().0.background.unwrap();
    assert_eq!((b.width, b.opacity), (30.0, 0.3));
    for (bad, expected) in [
        (
            "{ image: plan.svg, position: [0, 0], width: 30 }",
            "isn't one of the project's images",
        ),
        (
            "{ image: plan.png, position: [0, 0, 0], width: 30 }",
            "its top-left corner, `[x, z]`",
        ),
        (
            "{ image: plan.png, position: [0, 0], width: 0 }",
            "more than 0",
        ),
        (
            "{ image: plan.png, position: [0, 0], width: 30, opacity: 2 }",
            "from 0 (hidden) to 1",
        ),
    ] {
        let messages = errors(&replace(
            LAYOUT,
            "units: m",
            &format!("units: m\nbackground: {bad}"),
        ));
        assert!(
            messages.iter().any(|m| m.contains(expected)),
            "{bad}: {messages:?}"
        );
    }
}

#[test]
fn roads_bend_and_connections_lie_side_by_side() {
    // (#323) The warehouse's forklift road through two bends: a detour as
    // long as the model's 60 m (the objects are 11 m apart).
    let model = warehouse();
    let base = include_str!("../../../examples/templates/warehouse/model.layout.yaml");
    let with = |connections: &str| format!("{base}connections:\n{connections}");
    let (placed, warnings) = load_layout(
        &with("  to_racks: { model: road, via: [[9.75, 0, 20], [21, 0, 20]] }\n"),
        &model,
    )
    .unwrap();
    assert!(warnings.is_empty(), "{warnings:?}");
    let road = placed
        .conveyors
        .iter()
        .find(|c| c.name == "to_racks")
        .unwrap();
    assert_eq!(road.path.len(), 4);
    assert_eq!(road.path[1], [9.75, 0.0, 20.0]);
    // Far longer than the model's 60 m: drawn, with a warning.
    let (_, warnings_far) =
        load_layout(&with("  to_racks: { via: [[300, 0, 200]] }\n"), &model).unwrap();
    assert!(
        warnings_far
            .iter()
            .any(|w| w.message.contains("transport `to_racks` is drawn about")),
        "{warnings_far:?}"
    );
    // Only a transport's road bends.
    let (_, warnings) = load_layout(&with("  racks: { via: [[1, 0, 1]] }\n"), &model).unwrap();
    assert!(
        warnings.iter().any(|w| w
            .message
            .contains("only a transport's road bends: queue `racks`")),
        "{warnings:?}"
    );
    assert!(load_layout(&with("  to_racks: { via: [[1, 1]] }\n"), &model).is_err());
}

#[test]
fn several_queues_between_two_objects_lie_side_by_side() {
    let yaml = r#"
format: simulancer/0.1
name: lines
entities: { p: {} }
sources: { door: { creates: p, interarrival: "1 min", output: { rule: round_robin } } }
servers: { desk: { process_time: "30 s", input: { rule: priority, order: [red, yellow, green] } } }
queues:
  red: { from: door, to: desk }
  yellow: { from: door, to: desk }
  green: { from: door, to: desk }
  out: { from: desk, to: gone }
sinks: { gone: {} }
experiment: { replications: 1, run_length: "1 h" }
"#;
    let model = load_str(yaml).unwrap();
    let layout = "format: simulancer-layout/0.1\nunits: m\nobjects:\n  door: { position: [0, 0, 0] }\n  desk: { position: [10, 0, 0] }\n  gone: { position: [20, 0, 0] }\n";
    let (placed, warnings) = load_layout(layout, &model).unwrap();
    assert!(warnings.is_empty(), "{warnings:?}");
    let z = |name: &str| {
        placed
            .conveyors
            .iter()
            .find(|c| c.name == name)
            .unwrap()
            .path[0][2]
    };
    // Half a meter apart, around the middle; the one alone in the middle.
    assert_eq!(
        (z("red"), z("yellow"), z("green"), z("out")),
        (-0.5, 0.0, 0.5, 0.0)
    );
}
