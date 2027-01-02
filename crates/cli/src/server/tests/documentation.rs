//! Projects' pages and images.

use std::fs;

use axum::http::{StatusCode, header};
use serde_json::{Value, json};

use crate::server::documentation::IMAGE_LIMIT;

use super::{app, call, call_bytes};

#[tokio::test]
async fn documentation_is_saved_with_the_model() {
    let (app, root) = app("documentation");
    let uri = "/api/v1/projects/bank-branch";
    let (_, project) = call(&app, "GET", uri, None).await;
    assert!(
        project["documentation"]
            .as_str()
            .unwrap()
            .starts_with("# Bank branch\n")
    );
    assert!(
        project["documentation_html"]
            .as_str()
            .unwrap()
            .starts_with("<h1>Bank branch</h1>")
    );

    // A copy keeps it; a blank project has none.
    let copy = json!({ "id": "branch-2", "from": "bank-branch" });
    call(&app, "POST", "/api/v1/projects", Some(copy)).await;
    let (_, copied) = call(&app, "GET", "/api/v1/projects/branch-2", None).await;
    assert_eq!(copied["documentation"], project["documentation"]);
    call(
        &app,
        "POST",
        "/api/v1/projects",
        Some(json!({ "id": "empty" })),
    )
    .await;
    let (_, blank) = call(&app, "GET", "/api/v1/projects/empty", None).await;
    assert_eq!(blank["documentation"], "");
    assert_eq!(blank["documentation_html"], "");

    // Checking renders the draft, safely; nothing is written.
    let draft = "# Notes\n\nTellers <script>x()</script> rotate.";
    let (_, checked) = call(
        &app,
        "POST",
        &format!("{uri}/check"),
        Some(json!({ "documentation": draft })),
    )
    .await;
    let html = checked["documentation_html"].as_str().unwrap();
    assert!(
        html.contains("<h1>Notes</h1>") && !html.contains("<script"),
        "{html}"
    );
    assert!(
        fs::read_to_string(root.join("projects/bank-branch/README.md"))
            .unwrap()
            .starts_with("# Bank")
    );

    // Saving writes README.md as a version; published versions keep theirs.
    let save = json!({ "documentation": draft, "message": "Explained the tellers" });
    let (status, saved) = call(&app, "POST", &format!("{uri}/save"), Some(save)).await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(saved["saved"]["message"], "Explained the tellers");
    let (_, project) = call(&app, "GET", uri, None).await;
    assert_eq!(project["documentation"], format!("{draft}\n"));
    let (_, published) = call(&app, "GET", &format!("{uri}?version=v1"), None).await;
    assert!(
        published["documentation"]
            .as_str()
            .unwrap()
            .starts_with("# Bank branch")
    );

    // Emptied, the file goes.
    let (status, _) = call(
        &app,
        "POST",
        &format!("{uri}/save"),
        Some(json!({ "documentation": "  \n" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(!root.join("projects/bank-branch/README.md").exists());
    let (_, project) = call(&app, "GET", uri, None).await;
    assert_eq!(project["documentation"], "");
    fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn documentation_has_pages_that_link_to_each_other() {
    let (app, root) = app("doc-pages");
    let uri = "/api/v1/projects/bank-branch";
    let (_, project) = call(&app, "GET", uri, None).await;
    let pages = project["pages"].as_array().unwrap();
    let own = pages.len(); // the template's README and its docs pages
    assert!(own > 1);
    assert_eq!(pages[0]["page"], "");
    assert_eq!(pages[0]["file"], "README.md");
    assert_eq!(pages[0]["title"], "Bank branch");

    // Several pages are saved as one version; the home page links to them.
    let home = format!(
        "{}\nSee [the tellers](docs/tellers.md#breaks).\n",
        pages[0]["text"].as_str().unwrap()
    );
    let save = json!({
        "pages": {
            "": home,
            "tellers": "# Tellers\n\nBack [home](../README.md), on to [Queues](queues.md).",
            "queues": "# Queues\n\nOne line for all tellers.",
        },
        "message": "Wrote the pages",
    });
    let (status, saved) = call(&app, "POST", &format!("{uri}/save"), Some(save)).await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(saved["saved"]["message"], "Wrote the pages");
    assert!(root.join("projects/bank-branch/docs/tellers.md").exists());
    let (_, project) = call(&app, "GET", uri, None).await;
    let pages = project["pages"].as_array().unwrap();
    let titles: Vec<&str> = pages.iter().map(|p| p["title"].as_str().unwrap()).collect();
    assert_eq!(pages.len(), own + 2);
    assert_eq!(titles[0], "Bank branch", "home first");
    assert!(titles[1..].is_sorted(), "then by title: {titles:?}");
    let page = |name: &str| pages.iter().find(|p| p["page"] == name).unwrap();
    assert_eq!(page("queues")["title"], "Queues");
    let home_links = pages[0]["links"].as_array().unwrap();
    assert!(home_links.contains(&json!("tellers")), "{home_links:?}");
    assert!(
        pages[0]["html"]
            .as_str()
            .unwrap()
            .contains(r##"href="?page=tellers#breaks""##)
    );
    assert_eq!(page("tellers")["links"], json!(["", "queues"]));
    // The published version has only its own pages.
    let (_, published) = call(&app, "GET", &format!("{uri}?version=v1"), None).await;
    assert_eq!(published["pages"].as_array().unwrap().len(), own);

    // Checking renders the pages being edited.
    let (_, checked) = call(
        &app,
        "POST",
        &format!("{uri}/check"),
        Some(json!({ "pages": { "queues": "[x](tellers.md)" } })),
    )
    .await;
    assert_eq!(checked["pages"]["queues"]["links"], json!(["tellers"]));
    let (status, _) = call(
        &app,
        "POST",
        &format!("{uri}/save"),
        Some(json!({ "pages": { "../x": "# X" } })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    // Renaming fixes the links to it, and its title.
    let rename = json!({ "from": "tellers", "to": "teller-rules", "title": "Teller rules" });
    let (status, renamed) = call(&app, "POST", &format!("{uri}/pages/rename"), Some(rename)).await;
    assert_eq!(status, StatusCode::OK, "{renamed}");
    assert_eq!(
        renamed["saved"]["message"],
        "Renamed the page “Tellers” to “Teller rules”"
    );
    let (_, project) = call(&app, "GET", uri, None).await;
    let page = |name: &str| {
        project["pages"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["page"] == name)
            .cloned()
    };
    assert!(page("tellers").is_none());
    let renamed = page("teller-rules").unwrap();
    assert!(
        renamed["text"]
            .as_str()
            .unwrap()
            .starts_with("# Teller rules\n")
    );
    assert!(
        page("").unwrap()["text"]
            .as_str()
            .unwrap()
            .contains("(docs/teller-rules.md#breaks)")
    );
    let (status, _) = call(
        &app,
        "POST",
        &format!("{uri}/pages/rename"),
        Some(json!({ "from": "queues", "to": "teller-rules" })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);

    // A copy has the pages; a page is removed by saving it as null.
    let copy = json!({ "id": "branch-2", "from": "bank-branch" });
    call(&app, "POST", "/api/v1/projects", Some(copy)).await;
    let (_, copied) = call(&app, "GET", "/api/v1/projects/branch-2", None).await;
    assert_eq!(copied["pages"].as_array().unwrap().len(), own + 2);
    let remove = json!({ "pages": { "queues": null }, "message": "Deleted the page Queues" });
    let (status, _) = call(&app, "POST", &format!("{uri}/save"), Some(remove)).await;
    assert_eq!(status, StatusCode::OK);
    assert!(!root.join("projects/bank-branch/docs/queues.md").exists());
    fs::remove_dir_all(root).unwrap();
}

/// A page saved from an old tab doesn't replace what was saved since.
#[tokio::test]
async fn pages_changed_since_are_not_replaced() {
    let (app, root) = app("doc-conflicts");
    let uri = "/api/v1/projects/bank-branch";
    let save = format!("{uri}/save");
    let (_, opened) = call(&app, "GET", uri, None).await;
    let home = opened["pages"][0]["text"].clone();
    let versions = opened["history"].as_array().unwrap().len();
    let write = |pages: Value, before: Value| json!({ "pages": pages, "pages_before": before });

    // Two people open it; the first to save goes through.
    let first = write(
        json!({ "": "# First", "rules": "# Rules" }),
        json!({ "": home, "rules": null }),
    );
    let (status, saved) = call(&app, "POST", &save, Some(first)).await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    // The second's page, the same new page, a removal, and what goes with
    // them (another page, the model) are all refused.
    let text = "# First\n";
    for (mut body, changed) in [
        (
            write(json!({ "": "# Second" }), json!({ "": home })),
            json!([""]),
        ),
        (
            write(json!({ "rules": "# Mine" }), json!({ "rules": null })),
            json!(["rules"]),
        ),
        (write(json!({ "": null }), json!({ "": home })), json!([""])),
        (
            write(
                json!({ "": "# Second", "more": "# More" }),
                json!({ "": home, "more": null }),
            ),
            json!([""]),
        ),
    ] {
        body["changes"] = json!({ "experiment.seed": 77 });
        let (status, answer) = call(&app, "POST", &save, Some(body)).await;
        assert_eq!(status, StatusCode::CONFLICT, "{answer}");
        assert_eq!(answer["pages_changed"], changed);
    }
    let (_, now) = call(&app, "GET", uri, None).await;
    assert_eq!(now["pages"][0]["text"], text);
    assert_ne!(now["tree"]["experiment"]["seed"], 77);
    assert_eq!(now["history"].as_array().unwrap().len(), versions + 1);
    assert!(!root.join("projects/bank-branch/docs/more.md").exists());

    // From what's saved now it goes through, and so does a script that
    // doesn't say what it started from.
    let again = write(json!({ "": "# Second" }), json!({ "": text }));
    let (status, _) = call(&app, "POST", &save, Some(again)).await;
    assert_eq!(status, StatusCode::OK);
    let script = json!({ "pages": { "": "# Script" } });
    let (status, _) = call(&app, "POST", &save, Some(script)).await;
    assert_eq!(status, StatusCode::OK);
    // A page someone removed is no longer what was opened.
    let gone = json!({ "pages": { "rules": null } });
    call(&app, "POST", &save, Some(gone)).await;
    let late = write(
        json!({ "rules": "# Late" }),
        json!({ "rules": "# Rules\n" }),
    );
    let (status, _) = call(&app, "POST", &save, Some(late)).await;
    assert_eq!(status, StatusCode::CONFLICT);
    // Names are checked before any file is read.
    let outside = write(json!({ "": "# X" }), json!({ "../../x": "a" }));
    let (status, _) = call(&app, "POST", &save, Some(outside)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn the_documentation_shows_the_projects_images() {
    let (app, root) = app("doc-images");
    let uri = "/api/v1/projects/bank-branch";
    let png = [b"\x89PNG\r\n\x1a\n".as_slice(), &[0; 64]].concat();
    let (status, _, body) = call_bytes(
        &app,
        "PUT",
        &format!("{uri}/images/front-door.png"),
        png.clone(),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    assert!(
        root.join("projects/bank-branch/docs/images/front-door.png")
            .exists()
    );

    // Served as what it is, from the working copy; listed with its size.
    let (status, headers, bytes) =
        call_bytes(&app, "GET", &format!("{uri}/images/front-door.png"), vec![]).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers[header::CONTENT_TYPE], "image/png");
    assert_eq!(headers[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
    assert_eq!(bytes, png);
    let (_, listed) = call(&app, "GET", &format!("{uri}/images"), None).await;
    assert_eq!(
        listed["images"],
        json!([{ "name": "front-door.png", "size": 72 }])
    );

    // Not an image, not a name, SVG, too big: refused.
    for (name, body, status) in [
        (
            "fake.png",
            b"<html>".to_vec(),
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
        ),
        ("Front Door.png", png.clone(), StatusCode::BAD_REQUEST),
        ("plan.svg", b"<svg/>".to_vec(), StatusCode::BAD_REQUEST),
        (
            "big.png",
            [png.as_slice(), &vec![0; IMAGE_LIMIT]].concat(),
            StatusCode::PAYLOAD_TOO_LARGE,
        ),
    ] {
        let (got, _, _) = call_bytes(
            &app,
            "PUT",
            &format!("{uri}/images/{}", name.replace(' ', "%20")),
            body,
        )
        .await;
        assert_eq!(got, status, "{name}");
    }

    // A page shows it; the published version's page gets it from that version.
    let save =
        json!({ "pages": { "": "# Bank\n\n![The front door](docs/images/front-door.png)\n" } });
    call(&app, "POST", &format!("{uri}/save"), Some(save)).await;
    call(&app, "POST", &format!("{uri}/publish"), Some(json!({}))).await;
    let (_, project) = call(&app, "GET", &format!("{uri}?version=latest"), None).await;
    let home = &project["pages"][0];
    assert_eq!(home["images"], json!(["front-door.png"]));
    let html = home["html"].as_str().unwrap();
    assert!(
        html.contains(r#"<img src="api/v1/projects/bank-branch/images/front-door.png?version=v2" alt="The front door" />"#),
        "{html}"
    );
    let (status, _, bytes) = call_bytes(
        &app,
        "GET",
        &format!("{uri}/images/front-door.png?version=v2"),
        vec![],
    )
    .await;
    assert_eq!((status, bytes), (StatusCode::OK, png.clone()));

    // A copy has it; removing it saves a version, and the published one keeps it.
    let copy = json!({ "id": "branch-2", "from": "bank-branch" });
    call(&app, "POST", "/api/v1/projects", Some(copy)).await;
    let (status, _, _) = call_bytes(
        &app,
        "GET",
        "/api/v1/projects/branch-2/images/front-door.png",
        vec![],
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _, _) = call_bytes(
        &app,
        "DELETE",
        &format!("{uri}/images/front-door.png"),
        vec![],
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _, _) =
        call_bytes(&app, "GET", &format!("{uri}/images/front-door.png"), vec![]).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _, _) = call_bytes(
        &app,
        "GET",
        &format!("{uri}/images/front-door.png?version=v2"),
        vec![],
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    fs::remove_dir_all(root).unwrap();
}
