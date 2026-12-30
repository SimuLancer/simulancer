//! Roles, when logins stay in the reverse proxy: *modelers* build, save and
//! publish models; *deciders* only use what's published, building scenarios
//! and comparing them on the Simulation page. The proxy sets a header with
//! the user's groups (`--role-header`); a user in one of the modeler groups
//! (`--modelers`) is a modeler, anyone else a decider, in every project.
//! With the server's own accounts, access goes by project (see `access`).

use axum::http::{HeaderMap, HeaderName};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Modeler,
    Decider,
}

#[derive(Debug, Clone)]
pub struct Roles {
    /// The header the proxy sets with the user's groups (or role).
    pub header: HeaderName,
    /// The values of it that make someone a modeler.
    pub modelers: Vec<String>,
}

impl Roles {
    /// Groups are separated by commas, semicolons or spaces, and compared
    /// ignoring case. A header that appears twice counts as one list.
    pub fn role(&self, headers: &HeaderMap) -> Role {
        let modeler = headers
            .get_all(&self.header)
            .iter()
            .filter_map(|v| v.to_str().ok())
            .flat_map(|v| v.split([',', ';', ' ']))
            .map(str::trim)
            .filter(|g| !g.is_empty())
            .any(|g| self.modelers.iter().any(|m| m.eq_ignore_ascii_case(g)));
        if modeler {
            Role::Modeler
        } else {
            Role::Decider
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups_from_the_header() {
        let roles = Roles {
            header: HeaderName::from_static("x-forwarded-groups"),
            modelers: vec!["engineering".into(), "simulation-modelers".into()],
        };
        let role = |value: Option<&str>| {
            let mut headers = HeaderMap::new();
            if let Some(v) = value {
                headers.insert("x-forwarded-groups", v.parse().unwrap());
            }
            roles.role(&headers)
        };
        assert_eq!(role(Some("staff, Engineering")), Role::Modeler);
        assert_eq!(role(Some("simulation-modelers")), Role::Modeler);
        assert_eq!(role(Some("staff;managers")), Role::Decider);
        assert_eq!(role(Some("engineering-interns")), Role::Decider);
        assert_eq!(role(None), Role::Decider);
    }
}
