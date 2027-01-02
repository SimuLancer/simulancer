//! What whoever sent a request may do, project by project.
//!
//! Each project has three doors: its Modeling page (building, saving and
//! publishing the model), its Simulation page (scenarios and comparisons of
//! published versions) and managing it (who opens the other two, archiving,
//! deleting). Whoever made a project has all three and opens the first two
//! to others; administrators have them all, everywhere. Reading the
//! documentation takes either page.
//!
//! `need` says what each request takes, in one place, and what it doesn't
//! list is for administrators only, so a route added later is closed until
//! it's listed. The few requests that name their project in the body, and the
//! lists, are checked by their handlers.

use axum::http::Method;
use serde::Serialize;

use crate::server::accounts::Person;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct May {
    pub modeling: bool,
    pub simulation: bool,
    pub manage: bool,
}

impl May {
    pub const ALL: May = May {
        modeling: true,
        simulation: true,
        manage: true,
    };
    /// What the proxy's deciders may do, in every project.
    const DECIDE: May = May {
        modeling: false,
        simulation: true,
        manage: false,
    };

    pub fn open(self, door: Door) -> bool {
        match door {
            Door::Modeling => self.modeling,
            Door::Simulation => self.simulation,
            Door::Either => self.modeling || self.simulation,
            Door::Manage => self.manage,
        }
    }

    /// Whether they see a version, or a run of it: the working copy is for
    /// who builds the model.
    pub fn see(self, published: bool) -> bool {
        self.modeling || (self.simulation && published)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Door {
    Modeling,
    Simulation,
    Either,
    Manage,
}

/// Who sent a request.
#[derive(Clone)]
pub enum Viewer {
    /// Nobody signs in, or the proxy says it's a modeler.
    Anyone,
    /// The proxy says it's a decider.
    Decider,
    /// Signed in with an account of this server.
    Person(Person),
}

impl Viewer {
    pub fn may(&self, project: &str) -> May {
        match self {
            Viewer::Anyone => May::ALL,
            Viewer::Decider => May::DECIDE,
            Viewer::Person(p) => p.may(project),
        }
    }

    /// Everyone with an account makes projects of their own.
    pub fn may_create(&self) -> bool {
        !matches!(self, Viewer::Decider)
    }

    /// Whether what `need` doesn't list is open to them.
    pub fn may_all(&self) -> bool {
        match self {
            Viewer::Anyone => true,
            Viewer::Decider => false,
            Viewer::Person(p) => p.admin,
        }
    }

    pub fn person(&self) -> Option<&Person> {
        match self {
            Viewer::Person(p) => Some(p),
            _ => None,
        }
    }
}

/// What a request takes.
#[derive(Debug, PartialEq, Eq)]
pub enum Need<'a> {
    /// Nothing, or its handler checks it.
    Nothing,
    Project(&'a str, Door),
    /// A run of a project; `true` to remove it.
    Run(&'a str, bool),
    Comparison(&'a str),
    /// Not listed here.
    Unlisted,
}

pub fn need<'a>(method: &Method, path: &'a str, query: Option<&'a str>) -> Need<'a> {
    use Door::{Either, Manage, Modeling, Simulation};
    let read = matches!(*method, Method::GET | Method::HEAD);
    let segments: Vec<&str> = path.strip_prefix('/').unwrap_or(path).split('/').collect();
    let page = |door| {
        // Without a project, the page goes back to the list by itself.
        let id = query
            .into_iter()
            .flat_map(|q| q.split('&'))
            .find_map(|p| p.strip_prefix("project="));
        id.map_or(Need::Nothing, |id| Need::Project(id, door))
    };
    let project = |id, door| Need::Project(id, door);
    match (segments.as_slice(), read) {
        (["modeling"], true) => page(Modeling),
        (["simulation"], true) => page(Simulation),
        (["documentation"], true) => page(Either),
        ([""] | ["account"] | ["docs", ..], true) => Need::Nothing,

        (["api", "v1", "me" | "templates"], true) => Need::Nothing,
        (["api", "v1", "fit" | "logout" | "password"], false) => Need::Nothing,
        // Their handlers want an administrator.
        (["api", "v1", "accounts", ..], _) => Need::Nothing,
        // Their handlers look at each project, or at the one in the body.
        (["api", "v1", "projects" | "runs" | "comparisons"], _) => Need::Nothing,
        (["api", "v1", "select"], false) => Need::Nothing,

        // Its handler keeps the working copy to who builds the model.
        (["api", "v1", "projects", id], true) => project(id, Either),
        (["api", "v1", "projects", id], false) if method == Method::PATCH => project(id, Modeling),
        (["api", "v1", "projects", id, "images", _], true) => project(id, Either),
        (["api", "v1", "projects", id, "scenarios", ..], _) => project(id, Simulation),
        (
            [
                "api",
                "v1",
                "projects",
                id,
                "check" | "save" | "publish" | "pages" | "images" | "data",
                ..,
            ],
            _,
        ) => project(id, Modeling),
        // Deleting it, archiving and restoring it, and who has access.
        (["api", "v1", "projects", id, ..], _) => project(id, Manage),

        (["api", "v1", "runs", id, ..], _) => Need::Run(id, !read),
        (["api", "v1", "comparisons", id, ..], true) => Need::Comparison(id),
        _ => Need::Unlisted,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_requests_take() {
        use Door::*;
        let get = |path| need(&Method::GET, path, Some("x=1&project=line&y=2"));
        assert_eq!(get("/modeling"), Need::Project("line", Modeling));
        assert_eq!(get("/simulation"), Need::Project("line", Simulation));
        assert_eq!(get("/documentation"), Need::Project("line", Either));
        assert_eq!(need(&Method::GET, "/modeling", None), Need::Nothing);
        assert_eq!(get("/api/v1/projects/line"), Need::Project("line", Either));
        assert_eq!(
            get("/api/v1/projects/line/data"),
            Need::Project("line", Modeling)
        );
        assert_eq!(
            get("/api/v1/runs/r1/files/report.html"),
            Need::Run("r1", false)
        );
        for (method, path, door) in [
            (Method::PATCH, "/api/v1/projects/line", Modeling),
            (Method::DELETE, "/api/v1/projects/line", Manage),
            (Method::POST, "/api/v1/projects/line/save", Modeling),
            (Method::POST, "/api/v1/projects/line/publish", Modeling),
            (Method::POST, "/api/v1/projects/line/pages/rename", Modeling),
            (Method::PUT, "/api/v1/projects/line/images/a.png", Modeling),
            (Method::POST, "/api/v1/projects/line/archive", Manage),
            (Method::POST, "/api/v1/projects/line/restore", Manage),
            (Method::PUT, "/api/v1/projects/line/access", Manage),
            (
                Method::PUT,
                "/api/v1/projects/line/scenarios/s1",
                Simulation,
            ),
            // Something new about a project starts with who manages it.
            (Method::GET, "/api/v1/projects/line/news", Manage),
        ] {
            assert_eq!(
                need(&method, path, None),
                Need::Project("line", door),
                "{path}"
            );
        }
        assert_eq!(
            need(&Method::DELETE, "/api/v1/runs/r1", None),
            Need::Run("r1", true)
        );
        for path in ["/api/v1/news", "/news", "/api/v2/projects", "//modeling"] {
            assert_eq!(get(path), Need::Unlisted, "{path}");
        }
    }
}
