//! Paced lines: stations that all move on together, at the takt.

use crate::events::Event;
use crate::trace::Observer;

use super::Sim;

impl<'a, O: Observer> Sim<'a, O> {
    /// Whether a station is still working on its part (or paused mid-part).
    fn station_busy(&self, server: usize) -> bool {
        let slots = &self.servers[server].slots;
        slots.busy + slots.suspended > 0
    }

    /// Whether any of a line's stations is off shift: then the line isn't
    /// stopped, it's off.
    fn line_off(&self, line: usize) -> bool {
        self.spec.lines[line]
            .stations
            .iter()
            .any(|&s| self.servers[s].off_shift)
    }

    /// The takt is up: the line moves on if every station is done, or waits.
    pub(super) fn takt_up(&mut self, line: usize) {
        let stations = &self.spec.lines[line].stations;
        if stations.iter().any(|&s| self.station_busy(s)) {
            let off = self.line_off(line);
            let l = &mut self.lines[line];
            l.waiting_since = Some(self.now);
            if !off {
                l.stops += 1;
            }
        } else {
            self.move_line(line);
        }
    }

    /// A station of a waiting line finished: if it was the last, the line moves.
    pub(super) fn station_done(&mut self, server: usize) {
        let Some(line) = self.line_of[server] else {
            return;
        };
        if self.lines[line].waiting_since.is_none() {
            return;
        }
        let stations = &self.spec.lines[line].stations;
        if stations.iter().any(|&s| self.station_busy(s)) {
            return;
        }
        let k = stations
            .iter()
            .position(|&s| s == server)
            .expect("a station");
        if !self.line_off(line) {
            self.lines[line].stopped_by[k] += 1;
        }
        self.move_line(line);
    }

    /// Every station lets its part go, the last first so each has room
    /// before the one before it hands over; the next takt starts now.
    fn move_line(&mut self, line: usize) {
        let l = &mut self.lines[line];
        l.waiting_since = None;
        l.moves += 1;
        l.moving = true;
        for i in (0..self.spec.lines[line].stations.len()).rev() {
            let station = self.spec.lines[line].stations[i];
            self.release_blocked(station);
        }
        let l = &mut self.lines[line];
        l.moving = false;
        l.generation += 1;
        let generation = l.generation;
        self.events.schedule(
            self.now + self.spec.lines[line].takt,
            Event::Index { line, generation },
        );
    }
}
