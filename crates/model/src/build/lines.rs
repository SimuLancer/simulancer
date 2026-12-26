//! Paced lines.

use simulancer_engine::spec::PacedLine;

use crate::raw::{self, RawModel};
use crate::units::Dimension;

use super::Builder;

impl Builder<'_> {
    /// The model's paced lines. They have their own namespace: only `lines`
    /// names them.
    pub(super) fn lines(&mut self, raw: &RawModel) -> Vec<PacedLine> {
        let mut lines = Vec::new();
        let mut in_a_line: Vec<Option<&str>> = vec![None; raw.servers.0.len()];
        for (name, l) in &raw.lines.0 {
            self.check_name(name);
            let takt = self
                .positive_quantity(&l.takt, Dimension::Time, "takt")
                .and_then(|t| self.fixed_time(&l.takt, t, "`takt`"));
            let mut stations = Vec::new();
            let mut ok = true;
            for station in &l.stations.value {
                let Some(i) = raw.servers.0.iter().position(|(n, _)| n.value == *station) else {
                    self.error(
                        &l.stations,
                        format!("line `{}`: `{station}` isn't a server", name.value),
                    );
                    ok = false;
                    continue;
                };
                if raw.servers.0[i]
                    .1
                    .capacity
                    .as_ref()
                    .is_some_and(|c| !matches!(c.value, raw::RawCapacity::Fixed(1)))
                    || raw.servers.0[i].1.batch.is_some()
                {
                    self.error(&l.stations, format!("line `{}`: station `{station}` must hold one part at a time (capacity 1, no batches)", name.value));
                    ok = false;
                }
                if let Some(other) = in_a_line[i] {
                    self.error(
                        &l.stations,
                        format!("`{station}` is already a station of line `{other}`"),
                    );
                    ok = false;
                }
                in_a_line[i] = Some(name.value.as_str());
                stations.push(i);
            }
            if l.stations.value.len() < 2 {
                self.error(
                    &l.stations,
                    format!("line `{}` needs at least two stations", name.value),
                );
                ok = false;
            }
            if let (true, Some(takt)) = (ok, takt) {
                lines.push(PacedLine {
                    name: name.value.clone(),
                    stations,
                    takt,
                });
            }
        }
        lines
    }
}
