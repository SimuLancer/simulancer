//! A project's documentation: Markdown rendered to HTML on the server, so
//! every client shows the same thing and the pages load no Markdown library.
//!
//! The documentation is shared with everyone who opens the project, so the
//! output is safe to put in a page: HTML written in the Markdown is shown as
//! text, links go only to web pages, e-mail addresses or within the page,
//! and images become links to them (the pages load nothing they don't ship),
//! except the project's own (`docs/images/`, #179), which the server serves.
//!
//! The documentation has pages (`README.md`, the home page, and
//! `docs/<page>.md`) that link to each other with plain relative links, as on
//! GitHub or in an editor: `[Shifts](docs/shifts.md)` from the home page,
//! `[Shifts](shifts.md)` from another page. They're rendered as `?page=shifts`
//! (with the `#section`, if any), for the page to complete with the project.
//!
//! A page can also link to something in the model, `[mill A](model:servers.mill_a)`
//! (a section and a name, as in a scenario's `changes`; `decisions.<id>` for a
//! decision). It's rendered as `?model=servers.mill_a`, which the page turns
//! into a link to the Modeling page with it selected.

use pulldown_cmark::{CowStr, Event, HeadingLevel, Options, Parser, Tag, TagEnd, html};

use crate::projects::{IMAGES_DIR, image_type, page_file, page_of_file};

const OPTIONS: Options = Options::ENABLE_TABLES
    .union(Options::ENABLE_STRIKETHROUGH)
    .union(Options::ENABLE_TASKLISTS);

/// A documentation page, rendered: its HTML, and the pages it links to.
pub struct Rendered {
    pub html: String,
    /// The pages linked to, in order, once each ("" is the home page).
    pub links: Vec<String>,
    /// The project's images shown, in order, once each.
    pub images: Vec<String>,
}

/// Where the page gets an image of the project from: its name -> address.
pub type ImageUrl<'a> = &'a dyn Fn(&str) -> String;

/// The home page (`README.md`) as HTML.
pub fn to_html(text: &str) -> String {
    render(text, crate::projects::DOCUMENTATION_FILE, None).html
}

/// A page as HTML: `from` is its file, which relative links start from. With
/// `image_url`, the project's images are shown, from there.
pub fn render(text: &str, from: &str, image_url: Option<ImageUrl>) -> Rendered {
    let mut links: Vec<String> = Vec::new();
    let mut images: Vec<String> = Vec::new();
    let mut shown_image = false;
    // Links can't nest, so one flag per kind says which end to drop or rewrite.
    let mut dropped_link = false;
    let mut image_as_link = false;
    let mut in_link = false;
    let events = Parser::new_ext(text, OPTIONS).filter_map(|event| match event {
        Event::Html(t) | Event::InlineHtml(t) => Some(Event::Text(t)),
        Event::Start(Tag::HtmlBlock) => Some(Event::Start(Tag::Paragraph)),
        Event::End(TagEnd::HtmlBlock) => Some(Event::End(TagEnd::Paragraph)),
        Event::Start(Tag::Link {
            link_type,
            dest_url,
            title,
            id,
        }) => {
            if let Some((section, name)) = model_link(&dest_url) {
                in_link = true;
                Some(Event::Start(Tag::Link {
                    link_type,
                    dest_url: CowStr::from(format!("?model={section}.{name}")),
                    title,
                    id,
                }))
            } else if safe_url(&dest_url) {
                in_link = true;
                let dest_url = match page_link(from, &dest_url) {
                    Some((page, section)) => {
                        if !links.contains(&page) {
                            links.push(page.clone());
                        }
                        let section = section.map(|s| format!("#{s}")).unwrap_or_default();
                        CowStr::from(format!("?page={page}{section}"))
                    }
                    None => dest_url,
                };
                Some(Event::Start(Tag::Link {
                    link_type,
                    dest_url,
                    title,
                    id,
                }))
            } else {
                dropped_link = true;
                None
            }
        }
        Event::End(TagEnd::Link) => {
            in_link = false;
            if std::mem::take(&mut dropped_link) {
                None
            } else {
                Some(Event::End(TagEnd::Link))
            }
        }
        // An image is shown as a link with its description; inside a link,
        // or with an unsafe address, as the description alone.
        Event::Start(Tag::Image {
            link_type,
            dest_url,
            title,
            id,
        }) => {
            if let (Some(url_of), Some(name)) = (image_url, project_image(from, &dest_url)) {
                if !images.contains(&name) {
                    images.push(name.clone());
                }
                shown_image = true;
                return Some(Event::Start(Tag::Image {
                    link_type,
                    dest_url: CowStr::from(url_of(&name)),
                    title,
                    id,
                }));
            }
            if in_link || dropped_link || !safe_url(&dest_url) {
                None
            } else {
                image_as_link = true;
                Some(Event::Start(Tag::Link {
                    link_type,
                    dest_url,
                    title,
                    id,
                }))
            }
        }
        Event::End(TagEnd::Image) => {
            if std::mem::take(&mut shown_image) {
                Some(Event::End(TagEnd::Image))
            } else {
                std::mem::take(&mut image_as_link).then_some(Event::End(TagEnd::Link))
            }
        }
        other => Some(other),
    });
    let mut out = String::new();
    html::push_html(&mut out, events);
    Rendered {
        html: out,
        links,
        images,
    }
}

/// The image of the project an image in `from` shows, if it's one:
/// `docs/images/line.png` from the home page, `images/line.png` from a page.
pub fn project_image(from: &str, dest: &str) -> Option<String> {
    let (path, _) = resolve(from, dest)?;
    let name = path.strip_prefix(IMAGES_DIR)?.strip_prefix('/')?;
    image_type(name).map(|_| name.to_string())
}

/// The page a link in `from` goes to, if it's a relative link to one of the
/// documentation's pages: (page, section).
pub fn page_link(from: &str, dest: &str) -> Option<(String, Option<String>)> {
    let (path, section) = resolve(from, dest)?;
    Some((page_of_file(&path)?, section))
}

/// A relative link in `from` as a path in the project: (path, section).
fn resolve(from: &str, dest: &str) -> Option<(String, Option<String>)> {
    let dest = dest.trim();
    // Not a web address, an e-mail, a link within the page or from the root.
    let scheme = dest
        .find(':')
        .is_some_and(|colon| !dest[..colon].contains(['/', '?', '#']));
    if dest.is_empty() || scheme || dest.starts_with(['/', '#']) || dest.contains('?') {
        return None;
    }
    let (path, section) = match dest.split_once('#') {
        Some((path, section)) => (path, (!section.is_empty()).then(|| section.to_string())),
        None => (dest, None),
    };
    let mut parts: Vec<&str> = from.split('/').collect();
    parts.pop();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            _ => parts.push(part),
        }
    }
    Some((parts.join("/"), section))
}

/// A link to something in the model, `model:servers.mill_a`: (section, name).
pub fn model_link(dest: &str) -> Option<(&str, &str)> {
    let (section, name) = dest.trim().strip_prefix("model:")?.split_once('.')?;
    let section_ok =
        !section.is_empty() && section.chars().all(|c| c.is_ascii_lowercase() || c == '_');
    let name_ok = name.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_')
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
    (section_ok && name_ok).then_some((section, name))
}

/// How `from` links to `page`: a path relative to `from`'s folder.
pub fn link_to(from: &str, page: &str) -> String {
    let file = page_file(page);
    match from.rsplit_once('/') {
        // From a page in docs/: a sibling, or the home page one folder up.
        Some((dir, _)) => file
            .strip_prefix(&format!("{dir}/"))
            .map_or_else(|| format!("../{file}"), str::to_string),
        None => file,
    }
}

/// The page's title: its first top-level heading, as text.
pub fn title(text: &str) -> Option<String> {
    let mut title: Option<String> = None;
    for event in Parser::new_ext(text, OPTIONS) {
        match event {
            Event::Start(Tag::Heading {
                level: HeadingLevel::H1,
                ..
            }) => {
                title = Some(String::new());
            }
            Event::End(TagEnd::Heading(HeadingLevel::H1)) if title.is_some() => break,
            Event::Text(t) | Event::Code(t) => {
                if let Some(title) = &mut title {
                    title.push_str(&t);
                }
            }
            _ => {}
        }
    }
    title
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty())
}

/// `text` with `title` as its first top-level heading, or a new heading on
/// top if it has none.
pub fn retitle(text: &str, title: &str) -> String {
    let heading = Parser::new_ext(text, OPTIONS)
        .into_offset_iter()
        .find_map(|(event, range)| {
            matches!(
                event,
                Event::Start(Tag::Heading {
                    level: HeadingLevel::H1,
                    ..
                })
            )
            .then_some(range)
        });
    match heading {
        Some(range) => {
            let end = if text[range.clone()].ends_with('\n') {
                "\n"
            } else {
                ""
            };
            let mut out = text.to_string();
            out.replace_range(range, &format!("# {title}{end}"));
            out
        }
        None => format!("# {title}\n\n{text}"),
    }
}

/// `text` (the page in `from`) with its links to page `old` going to `new`
/// instead, sections kept; `None` if it has none. Only inline links
/// (`[text](address)`) are changed, which is how pages link to each other.
pub fn retarget_links(text: &str, from: &str, old: &str, new: &str) -> Option<String> {
    let mut edits = Vec::new();
    for (event, range) in Parser::new_ext(text, OPTIONS).into_offset_iter() {
        let Event::Start(Tag::Link { dest_url, .. }) = event else {
            continue;
        };
        let Some((page, section)) = page_link(from, &dest_url) else {
            continue;
        };
        let Some(at) = text[range.clone()].rfind(&*dest_url) else {
            continue;
        };
        if page == old {
            let section = section.map(|s| format!("#{s}")).unwrap_or_default();
            edits.push((
                range.start + at,
                dest_url.len(),
                format!("{}{section}", link_to(from, new)),
            ));
        }
    }
    if edits.is_empty() {
        return None;
    }
    let mut out = text.to_string();
    for (at, len, with) in edits.into_iter().rev() {
        out.replace_range(at..at + len, &with);
    }
    Some(out)
}

/// Web pages, e-mail, and addresses without a scheme (`#section`, `notes.md`).
fn safe_url(url: &CowStr) -> bool {
    let url: String = url
        .chars()
        .filter(|c| !c.is_whitespace() && !c.is_control())
        .collect();
    match url.find(':') {
        Some(colon) if !url[..colon].contains(['/', '?', '#']) => {
            let scheme = url[..colon].to_ascii_lowercase();
            matches!(scheme.as_str(), "http" | "https" | "mailto")
        }
        _ => true,
    }
}

#[cfg(test)]
mod tests {
    use super::{link_to, page_link, render, retarget_links, title, to_html};

    #[test]
    fn links_between_pages_go_to_the_page() {
        let home = render(
            "[Shifts](docs/shifts.md) [rules](./docs/rules.md#night) [file](data/a.csv) [web](https://x.org/docs/a.md)",
            "README.md",
            None,
        );
        assert!(
            home.html.contains(r#"<a href="?page=shifts">Shifts</a>"#),
            "{}",
            home.html
        );
        assert!(
            home.html
                .contains(r##"<a href="?page=rules#night">rules</a>"##),
            "{}",
            home.html
        );
        assert!(home.html.contains(r#"href="data/a.csv""#), "{}", home.html);
        assert!(
            home.html.contains(r#"href="https://x.org/docs/a.md""#),
            "{}",
            home.html
        );
        assert_eq!(home.links, ["shifts", "rules"]);
        let page = render(
            "[Home](../README.md) [Rules](rules.md) [again](rules.md)",
            "docs/shifts.md",
            None,
        );
        assert!(
            page.html.contains(r#"<a href="?page=">Home</a>"#),
            "{}",
            page.html
        );
        assert_eq!(page.links, ["", "rules"]);
    }

    #[test]
    fn links_to_the_model_name_what_they_point_at() {
        let page = render(
            "[mill A](model:servers.mill_a) [cut](model:distributions.cut_time) [x](model:servers) [y](model:Servers.a) [z](model:servers.a b)",
            "docs/a.md",
            None,
        );
        assert!(
            page.html
                .contains(r#"<a href="?model=servers.mill_a">mill A</a>"#),
            "{}",
            page.html
        );
        assert!(
            page.html
                .contains(r#"<a href="?model=distributions.cut_time">cut</a>"#),
            "{}",
            page.html
        );
        assert!(
            page.html.contains(" x y "),
            "malformed ones are text: {}",
            page.html
        );
        assert!(page.links.is_empty());
    }

    #[test]
    fn the_projects_images_are_shown() {
        let url = |name: &str| format!("api/v1/projects/p/images/{name}?version=v2");
        let home = render(
            "![The line](docs/images/line.jpg) ![again](./docs/images/line.jpg) ![svg](docs/images/a.svg) ![out](https://x.org/a.png)",
            "README.md",
            Some(&url),
        );
        assert!(
            home.html.contains(
                r#"<img src="api/v1/projects/p/images/line.jpg?version=v2" alt="The line" />"#
            ),
            "{}",
            home.html
        );
        assert!(
            home.html.contains(r#"<a href="docs/images/a.svg">svg</a>"#),
            "{}",
            home.html
        );
        assert!(
            home.html
                .contains(r#"<a href="https://x.org/a.png">out</a>"#),
            "{}",
            home.html
        );
        assert_eq!(home.images, ["line.jpg"]);
        let page = render(
            "![x](images/a-1.png) ![y](../docs/images/b.gif)",
            "docs/p.md",
            Some(&url),
        );
        assert_eq!(page.images, ["a-1.png", "b.gif"]);
        // Without a place to get them from (the old `documentation_html`), images stay links.
        assert!(
            !render("![x](docs/images/line.jpg)", "README.md", None)
                .html
                .contains("<img")
        );
    }

    #[test]
    fn only_pages_are_page_links() {
        for (from, dest) in [
            ("README.md", "docs/Shifts.md"),
            ("README.md", "docs/a/b.md"),
            ("README.md", "../docs/a.md"),
            ("README.md", "/docs/a.md"),
            ("README.md", "docs/a.md?x=1"),
            ("README.md", "mailto:docs/a.md"),
            ("docs/a.md", "a.txt"),
        ] {
            assert_eq!(page_link(from, dest), None, "{from} -> {dest}");
        }
        assert_eq!(
            page_link("docs/a.md", "../docs/b.md#x"),
            Some(("b".into(), Some("x".into())))
        );
    }

    #[test]
    fn a_page_links_back_relative_to_its_folder() {
        assert_eq!(link_to("README.md", "shifts"), "docs/shifts.md");
        assert_eq!(link_to("docs/a.md", "shifts"), "shifts.md");
        assert_eq!(link_to("docs/a.md", ""), "../README.md");
    }

    #[test]
    fn the_title_is_the_first_top_level_heading() {
        assert_eq!(
            title("Intro\n\n## Sub\n\n# The `night` *shift*\n\n# Other").as_deref(),
            Some("The night shift")
        );
        assert_eq!(title("No heading"), None);
    }

    #[test]
    fn retitling_replaces_the_first_heading() {
        use super::retitle;
        assert_eq!(
            retitle("Intro\n\n# Old\n\nText\n", "New"),
            "Intro\n\n# New\n\nText\n"
        );
        assert_eq!(retitle("Old\n===\n\nText", "New"), "# New\n\nText");
        assert_eq!(retitle("Text", "New"), "# New\n\nText");
    }

    #[test]
    fn renaming_a_page_fixes_the_links_to_it() {
        let text = "See [shifts](docs/shifts.md#night), [rules](docs/rules.md) and [again](./docs/shifts.md).";
        assert_eq!(
            retarget_links(text, "README.md", "shifts", "shift-rules").as_deref(),
            Some(
                "See [shifts](docs/shift-rules.md#night), [rules](docs/rules.md) and [again](docs/shift-rules.md)."
            )
        );
        assert_eq!(
            retarget_links("[s](shifts.md)", "docs/rules.md", "shifts", "night").as_deref(),
            Some("[s](night.md)")
        );
        assert_eq!(retarget_links(text, "README.md", "other", "x"), None);
    }

    #[test]
    fn renders_headings_lists_tables_and_links() {
        let html = to_html(
            "# Assumptions\n\n- Failures are **Weibull**\n- [Data](https://example.com/data)\n\n| a | b |\n|---|---|\n| 1 | 2 |\n",
        );
        assert!(html.contains("<h1>Assumptions</h1>"), "{html}");
        assert!(
            html.contains("<li>Failures are <strong>Weibull</strong></li>"),
            "{html}"
        );
        assert!(
            html.contains(r#"<a href="https://example.com/data">Data</a>"#),
            "{html}"
        );
        assert!(html.contains("<table>"), "{html}");
    }

    #[test]
    fn html_in_the_markdown_is_text() {
        let html = to_html("<script>alert(1)</script>\n\nA <b onclick=\"x()\">bold</b> claim\n");
        assert!(!html.contains("<script"), "{html}");
        assert!(!html.contains("<b "), "{html}");
        assert!(
            html.contains("&lt;script&gt;alert(1)&lt;/script&gt;"),
            "{html}"
        );
        assert!(
            html.contains("&lt;b onclick=\"x()\"&gt;bold&lt;/b&gt;"),
            "{html}"
        );
    }

    #[test]
    fn links_only_to_web_pages_mail_or_within() {
        let html = to_html(
            "[a](javascript:alert(1)) [b]( JavaScript:x) [c](data:text/html,x) [d](mailto:x@y.z) [e](#notes) [f](HTTPS://x.org)",
        );
        assert!(!html.to_lowercase().contains("javascript"), "{html}");
        assert!(!html.contains("data:"), "{html}");
        assert!(html.contains("<p>a b c "), "{html}");
        assert!(html.contains(r#"href="mailto:x@y.z""#), "{html}");
        assert!(html.contains(r##"href="#notes""##), "{html}");
        assert!(html.contains(r#"href="HTTPS://x.org""#), "{html}");
    }

    #[test]
    fn images_become_links() {
        let html = to_html(
            "![The line](https://x.org/line.png) ![x](javascript:y) [![in](https://x.org/i.png)](https://x.org)",
        );
        assert!(!html.contains("<img"), "{html}");
        assert!(
            html.contains(r#"<a href="https://x.org/line.png">The line</a>"#),
            "{html}"
        );
        assert!(!html.contains("javascript"), "{html}");
        assert!(html.contains(r#"<a href="https://x.org">in</a>"#), "{html}");
    }
}
