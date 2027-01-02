//! One replication of a model: the state of every object and the event loop.
//! What each kind of object does is in `sim/`, one file per subject.
//!
//! Rules:
//! - Each source's first part arrives at time 0.
//! - A source whose conveyor is full either waits, holding the part and not
//!   starting the next interarrival time until the part gets on, or drops it.
//! - Conveyors accumulate. Parts are points moving at the conveyor's speed.
//!   The head stops at the end if the next object can't take it, and the
//!   parts behind stop one spacing apart. A part can get on when the conveyor
//!   holds fewer than its capacity and the last part is at least one spacing
//!   from the entrance. All parts start moving again together when the head leaves.
//! - A server takes a part when it's up and has a free slot. A finished part
//!   stays in its slot (blocked) until an outgoing conveyor has room. Each
//!   blocked part leaves as soon as its conveyor has room; parts waiting for
//!   the same conveyor leave in the order they finished.
//! - Splitting (several outgoing conveyors): the conveyor is chosen when the
//!   part is ready to leave (created, or finished processing). `probability`
//!   draws from the object's own `routing` stream; `round_robin` takes the
//!   next output in turn; for both, the part waits for that conveyor.
//!   `first_available` takes the first output in order with room;
//!   `shortest_queue` the one holding the fewest parts (ties to the first
//!   listed) among those with room. For both, if none has room, the part
//!   waits for whichever gets room first.
//!   `by_condition` takes the first route whose condition holds for the part
//!   (its attributes and type, at that moment; the last route has none), and
//!   the part waits for that conveyor. Draws in conditions use the routing stream.
//! - Merging (several incoming conveyors): when the server can take a part,
//!   it picks among the conveyors whose head is waiting at the end, by
//!   `first_come` (earliest arrival at the end, ties to the input listed
//!   first), `priority` (input order) or `round_robin` (in turn, skipping
//!   empty inputs). The choice is made in a `Pull` event at the current time,
//!   after every event already due, so simultaneous arrivals compete fairly.
//! - Shared resources: a server starts a part only when it can take every
//!   resource unit it needs at once. Units are held while processing (also
//!   while suspended by a failure) and given back when processing finishes.
//!   Servers waiting for units wait in one queue: when units come back,
//!   waiting servers try again, those a resource's `order` lists first (in
//!   that order; for a server needing several resources, its best rank),
//!   then the rest in the order they started waiting. A server that can't
//!   start doesn't hold back one behind it that can.
//! - Carried resources: a server's `takes` are taken with its `needs` when a
//!   part starts (for each part of a batch; a kit's new part takes them), but
//!   the part keeps them until it finishes at a server whose `gives_back`
//!   names them. An assembled part carries what its components did; a split
//!   part's first part carries what it did. A part that gives up waiting
//!   gives back everything it carries.
//! - Patience: in a queue with `patience`, each part draws how long it will
//!   wait as it gets on. If it's still there when that time is up, it leaves
//!   (gives up) and is counted as lost; that makes room like any departure.
//! - Queue order: a queue lets parts go first in first out, last in first
//!   out, by an attribute (lowest or highest first) or by part type. A new
//!   part is placed by that order as it gets on (ties behind those already
//!   there), so the part at the front is always the next to go.
//! - Schedules repeat weekly; time 0 is Monday 00:00. Off shift, a source
//!   creates nothing (the first arrival of each shift comes at its start); a
//!   server stops like a failed one (processing pauses and resumes at the
//!   next shift, nothing is taken or released, failure clocks pause); a
//!   resource hands out no units, but units in use finish their part.
//! - Capacity by time of day (servers and resources), the same every day:
//!   when it drops, slots and units in use finish their part, and nothing
//!   new starts until fewer are in use than the capacity; when it rises,
//!   waiting parts start. On shift only; after a shift with `finish_work`,
//!   the capacity stays at the shift's last until the work in hand is done.
//!   Shares of time (busy, off shift) are of the capacity on duty, counting
//!   a slot or unit still finishing a part as on duty.
//! - Batch servers collect parts (any of their inputs, by the input rule)
//!   until the batch is full, then process them together: one process time,
//!   one set of resource units, one slot per part. Parts leave one by one.
//! - Assembly servers collect one kit at a time, taking a waiting part only
//!   if the kit still needs its type (others wait on their conveyor). A
//!   complete kit becomes one new part of the server's `makes` type, created
//!   when its earliest component was, and is processed like any part.
//! - Batches and kits are collected while the server is up, even if all its
//!   slots are busy; they start when there are enough free slots and units.
//! - Failure clocks run only while the server is up. `busy_time` clocks run
//!   only while at least one slot is processing. While the server is down it
//!   does nothing: no processing, no taking parts, no releasing blocked parts.
//! - Attributes: a part starts with every attribute's default. Its source's
//!   `sets` apply when it's created; a server's `sets` apply when its
//!   processing finishes, before it picks its way out. Formulas apply in
//!   order, each seeing the values set before it. Split parts inherit the
//!   finished part's attributes; an assembled part, those of the component
//!   whose clock it keeps.
//! - Events at the same time run in the order they were scheduled. Events at
//!   exactly the end of the run are not processed.

mod connections;
mod failures;
mod holds;
mod lines;
mod parts;
mod preemption;
mod resources;
mod routing;
mod schedules;
mod servers;
mod sources;
mod start;
mod statistics;
mod vehicles;

use std::cmp::Reverse;
use std::collections::{BinaryHeap, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};

use crate::SimTime;
use crate::events::{Event, EventList};
use crate::limits::{Limits, MOST_AT_ONCE, Stopped};
use crate::measuring::{Starts, Tracker};
use crate::results::{
    FloatAverage, Histogram, Path, ReplicationResult, Tally, TimeAverage, Totals, Tracked,
};
use crate::rng::Rng;
use crate::spec::{
    Arrivals, Conveyor, MAX_ATTRIBUTES, MAX_CARRIED, Node, Place, Restock, Spec, Timing,
};
use crate::trace::{Observer, PartId, TraceEvent};

/// Position tolerance in meters, for float error in positions.
const EPS: f64 = 1e-9;

#[derive(Debug, Clone, Copy)]
struct Part {
    id: PartId,
    created: SimTime,
    /// Index into [`Spec::entities`].
    entity: usize,
    /// Values of [`Spec::attributes`], in order; the rest are unused.
    attributes: [f64; MAX_ATTRIBUTES],
    /// Resource units it carries (`takes`), by carried resource (see
    /// `Sim::carried`).
    carrying: [u32; MAX_CARRIED],
    /// When its clock started for each time-between measure.
    starts: Starts,
    /// Seconds spent so far: processing that adds value, other processing,
    /// and traveling on conveyors and transports.
    spent: Spent,
    /// Taken out of service by a more urgent part (`preempts`): the
    /// processing it does when it starts again.
    left: Option<SimTime>,
    /// Made by a split (#321): the split part's id and how many it made, so
    /// `assembles: group` can bring them back together.
    group: Option<(PartId, u32)>,
}

/// A part's group: the split's, or a group of its own.
fn group_of(part: &Part) -> (PartId, u32) {
    part.group.unwrap_or((part.id, 1))
}

#[derive(Debug, Clone, Copy, Default)]
struct Spent {
    value_added: f64,
    other_processing: f64,
    travel: f64,
    /// What it cost so far ([`Spec::part_costs`]): processing that adds
    /// value, other processing, travel and waiting.
    cost: [f64; 4],
}

const VALUE_ADDED: usize = 0;

const OTHER_PROCESSING: usize = 1;

const TRAVEL: usize = 2;

const WAITING: usize = 3;

/// The conveyor a waiting part will leave on; `None` means any output with
/// room (`first_available`).
type Target = Option<usize>;

struct SourceState {
    rng: Rng,
    routing_rng: Rng,
    /// Draws the part type, for sources that create a mix.
    type_rng: Rng,
    /// Accepts or rejects candidate arrivals, for rate profiles (thinning).
    thinning_rng: Rng,
    /// A rate profile's `day_factor` on each day of the run, from day 0.
    day_factors: Vec<f64>,
    /// Draws how many parts arrive together (`group`).
    group_rng: Rng,
    /// Draws in the formulas of `sets`.
    sets_rng: Rng,
    next_output: usize,
    /// Parts waiting to get on a conveyor (`when_blocked: wait`), in order:
    /// one, or the rest of a group.
    held: VecDeque<(Part, Target)>,
    off_shift: bool,
    /// Bumped at each shift end, to cancel the pending arrival.
    arrival_generation: u64,
    /// Replayed arrivals (`Arrivals::Trace`): the next one's index.
    trace_next: usize,
    /// The replayed row whose parts are being made (#316).
    replay_row: Option<usize>,
    /// Replayed arrivals: when the pending one comes; `None` once the data
    /// has no more.
    trace_due: Option<SimTime>,
    created: u64,
    /// Created over the whole run (not reset after the warm-up): restocking
    /// counts it in the stock position.
    created_total: u64,
    lost: u64,
    blocked: TimeAverage,
    /// Parts expected to have arrived while it held a part and was on
    /// shift (`when_blocked: wait`): the arrivals it held back (#318).
    held_back: f64,
    /// Whether it held a part and was on shift since `held_since`, the
    /// last time `held_back` was brought up to date.
    holding: bool,
    held_since: SimTime,
    /// Restocking: parts ordered and not yet delivered.
    on_order: u64,
    on_order_avg: TimeAverage,
    orders: u64,
    lead_rng: Rng,
    /// Deliveries that came while off shift, delivered at the next shift.
    pending: VecDeque<u32>,
}

#[derive(Debug, Clone, Copy)]
enum Slot {
    Idle,
    Busy {
        part: Part,
        finish: SimTime,
        total: SimTime,
        /// Gives the server's resource units back when done (one slot per
        /// batch holds them).
        holds: bool,
    },
    /// Processing interrupted by a failure.
    Suspended {
        part: Part,
        remaining: SimTime,
        total: SimTime,
        holds: bool,
    },
    Blocked {
        part: Part,
        target: Target,
    },
}

/// A server's slots, counted by what they do, so an event costs the same
/// with 10 parts in service or 10,000 (#374).
///
/// A slot is made when a part first needs it, so time and memory follow the
/// parts a server holds, not its capacity: the rest are idle.
#[derive(Default)]
struct Slots {
    slots: Vec<Slot>,
    busy: usize,
    suspended: usize,
    blocked: usize,
    /// The idle ones among `slots`, the first on top.
    idle: BinaryHeap<Reverse<usize>>,
}

impl std::ops::Deref for Slots {
    type Target = [Slot];

    fn deref(&self) -> &[Slot] {
        &self.slots
    }
}

impl Slots {
    /// Slots with a part.
    fn in_use(&self) -> usize {
        self.busy + self.suspended + self.blocked
    }

    /// The first idle slot, a new one if all are in use.
    fn first_idle(&mut self) -> usize {
        if self.idle.is_empty() {
            self.idle.push(Reverse(self.slots.len()));
            self.slots.push(Slot::Idle);
        }
        self.idle.peek().expect("just made one").0
    }

    /// A part only goes in the first idle slot.
    fn set(&mut self, slot: usize, to: Slot) {
        let was_idle = matches!(self.slots[slot], Slot::Idle);
        if let Some(n) = self.count(self.slots[slot]) {
            *n -= 1;
        }
        self.slots[slot] = to;
        let is_idle = match self.count(to) {
            Some(n) => {
                *n += 1;
                false
            }
            None => true,
        };
        if was_idle && !is_idle {
            let first = self.idle.pop();
            debug_assert_eq!(first, Some(Reverse(slot)));
        } else if is_idle && !was_idle {
            self.idle.push(Reverse(slot));
        }
    }

    /// The count a slot is in; none when idle.
    fn count(&mut self, slot: Slot) -> Option<&mut usize> {
        match slot {
            Slot::Idle => None,
            Slot::Busy { .. } => Some(&mut self.busy),
            Slot::Suspended { .. } => Some(&mut self.suspended),
            Slot::Blocked { .. } => Some(&mut self.blocked),
        }
    }
}

struct FailureState {
    uptime_rng: Rng,
    downtime_rng: Rng,
    /// Uptime left until this failure happens, measured on its clock.
    remaining: SimTime,
    /// Counted in parts: the parts left until it happens (0 once it's due).
    by_parts: bool,
    parts_left: u32,
    /// When the clock last started running; `None` while paused.
    running_since: Option<SimTime>,
    generation: u64,
}

struct ServerState {
    rng: Rng,
    routing_rng: Rng,
    next_output: usize,
    /// Round-robin position among the inputs.
    next_input: usize,
    /// A `Pull` event is scheduled.
    pull_pending: bool,
    slots: Slots,
    capacity: usize,
    slot_generation: Vec<u64>,
    /// Slots holding finished parts, in the order they finished.
    blocked_order: VecDeque<usize>,
    /// Per slot: the rest of a split part, leaving after the blocked one.
    split_rest: Vec<VecDeque<Part>>,
    /// Per slot: the part type it's set up for (the last it started).
    set_up_for: Vec<Option<usize>>,
    changeover_rng: Rng,
    /// Process times that came out below zero (see [`time_for`]).
    not_times: u64,
    changeovers: u64,
    /// Seconds of setup started since the warm-up.
    setup_time: f64,
    /// Draws how many parts a split makes.
    split_rng: Rng,
    /// Draws in the formulas of `sets`.
    sets_rng: Rng,
    /// Waiting in the resource queue: a part is ready, units aren't.
    waiting_for_resources: bool,
    /// Per resource it needs or takes (#318): waiting for its units alone
    /// (short, or walking there), and for several at once.
    waiting_on: Vec<(usize, TimeAverage)>,
    waiting_on_several: TimeAverage,
    /// The batch or kit being collected.
    staging: Vec<Part>,
    /// When the batch being collected got its first part.
    staged_at: Option<SimTime>,
    /// `assembles: group`: the group being collected and its size.
    kit_group: Option<(PartId, u32)>,
    /// The kit's counts (one per component of the recipe), once its timed
    /// part is collected, when some come from a formula (#316).
    kit_counts: Option<Vec<u32>>,
    /// Draws in the formulas of kit counts.
    kit_rng: Rng,
    /// The batch has waited its longest: it starts with what it has.
    batch_due: bool,
    waiting: TimeAverage,
    /// Parts it holds: in its slots, collected for a batch or kit, or the
    /// rest of a split (for the model's level measures).
    parts: TimeAverage,
    failures: Vec<FailureState>,
    /// The failure the server is currently down for.
    down_for: Option<usize>,
    off_shift: bool,
    /// The shift is over, but it's finishing the work in hand.
    closing: bool,
    /// Slots open now: the capacity, or its value at this time of day.
    open: usize,
    overtime: TimeAverage,
    /// Slots on duty while in overtime (for costs).
    overtime_units: TimeAverage,
    off: TimeAverage,
    processed: u64,
    failure_count: u64,
    /// Parts taken out of service for a more urgent one.
    preempted: u64,
    /// Parts in hand scrapped by a failure (`on_failure: scrap`).
    scrapped: u64,
    /// When the current stop began, and the length of each stop, from the
    /// failure to the end of its repair (waiting for a technician included).
    down_since: SimTime,
    stops: Tally,
    busy: TimeAverage,
    blocked: TimeAverage,
    failed: TimeAverage,
}

impl ServerState {
    /// Working: not failed and on shift.
    fn is_up(&self) -> bool {
        self.down_for.is_none() && !self.off_shift
    }

    /// A failure counted in parts is due: the server takes no new part
    /// until it has happened.
    fn stop_due(&self) -> bool {
        self.failures
            .iter()
            .any(|f| f.by_parts && f.parts_left == 0)
    }

    /// A slot for a new part, the first idle one, if fewer than the open
    /// slots are in use.
    fn idle_slot(&mut self) -> Option<usize> {
        if self.free_slots() == 0 {
            return None;
        }
        let slot = self.slots.first_idle();
        if slot == self.slot_generation.len() {
            self.slot_generation.push(0);
            self.split_rest.push(VecDeque::new());
            self.set_up_for.push(None);
        }
        Some(slot)
    }

    /// How many more parts it can start now: idle slots, within the open ones.
    fn free_slots(&self) -> usize {
        self.open
            .min(self.capacity)
            .saturating_sub(self.slots.in_use())
    }

    fn any_busy(&self) -> bool {
        self.slots.busy > 0
    }
}

#[derive(Debug, Clone, Copy)]
struct OnBelt {
    part: Part,
    /// Position (m from the entrance) at `since`, assuming it has moved
    /// freely since then. The real position is capped by the end and by
    /// the part ahead; see `ConveyorState::positions`.
    pos: f64,
    since: SimTime,
    /// When it got on.
    entered: SimTime,
    /// On a transport, the fleet that carried it (0 elsewhere).
    fleet: usize,
}

struct ConveyorState {
    /// Front is the head (closest to the end).
    belt: VecDeque<OnBelt>,
    /// Bumped whenever the head changes, to invalidate `ReachEnd` events.
    generation: u64,
    /// The object feeding this conveyor is waiting for room.
    upstream_waiting: bool,
    /// When the current head reached the end (for `first_come` merging).
    head_arrived: Option<SimTime>,
    /// A live gate that reads the clock has a look scheduled.
    clock_check_due: bool,
    entered: u64,
    /// Time from getting on to leaving.
    time: Tally,
    time_by_type: Vec<Tally>,
    /// Queues only.
    times: Option<Histogram>,
    within_target: u64,
    gave_up: u64,
    /// The same two, per part type (queues).
    within_target_by_type: Vec<u64>,
    gave_up_by_type: Vec<u64>,
    /// Draws how long each part waits before giving up.
    patience_rng: Rng,
    /// Patiences that came out below zero (see [`time_for`]).
    not_times: u64,
    /// Parts that left over the whole run (not reset after the warm-up).
    departed_total: u64,
    /// Transports: parts waiting for a vehicle, with when they got on and
    /// whether a vehicle is on its way for them; and parts being carried.
    pickup: VecDeque<(Part, SimTime, bool)>,
    in_transit: usize,
    pickup_wait: Tally,
    /// Waits of parts put back after being taken out of service.
    requeued: Tally,
    parts: TimeAverage,
    full: TimeAverage,
    empty: TimeAverage,
    /// Non-accumulating conveyors: when the whole belt stopped, because its
    /// head reached the end and couldn't leave yet.
    stopped_at: Option<SimTime>,
    /// Held queues (`hold`): whether the head may go on.
    gate: Gate,
}

/// Whether a queue's head may go on.
#[derive(Debug, Clone, Copy)]
enum Gate {
    /// No hold.
    Open,
    /// Held until a signal: the parts at the front a signal has let go.
    Signal { released: usize },
    /// Held while a condition on the variables is false.
    Condition { open: bool },
    /// Held while a condition that reads the clock or the part at the front
    /// is false: worked out whenever someone asks.
    Live,
    /// Held until matched: the parts at the front a match has let go.
    Match { released: usize },
}

impl Gate {
    /// The parts at the front already let go, for gates that count them.
    fn released(&mut self) -> Option<&mut usize> {
        match self {
            Gate::Signal { released } | Gate::Match { released } => Some(released),
            Gate::Open | Gate::Condition { .. } | Gate::Live => None,
        }
    }
}

impl ConveyorState {
    /// Real positions at `now`, head first: each part is capped by the end
    /// (head) or by the part ahead minus one spacing. Lazy and allocation-free:
    /// this runs several times per event, so `.next()` for the head stops early.
    fn positions(&self, c: &Conveyor, now: SimTime) -> impl Iterator<Item = f64> + '_ {
        let (speed, spacing) = (c.speed, c.spacing);
        // A stopped non-accumulating belt hasn't moved since it stopped; a
        // part put on it since then hasn't moved at all.
        let moving_until = match self.stopped_at {
            Some(t) if !c.accumulating => t.min(now),
            _ => now,
        };
        let mut limit = c.length;
        self.belt.iter().map(move |p| {
            let moved = (moving_until - p.since).as_secs_f64().max(0.0);
            let free = p.pos + speed * moved;
            let pos = free.min(limit);
            limit = pos - spacing;
            pos
        })
    }

    /// Parts on it: on the belt, and for a transport, waiting or on their way.
    fn occupancy(&self) -> usize {
        self.belt.len() + self.pickup.len() + self.in_transit
    }

    fn can_enter(&self, c: &Conveyor, now: SimTime) -> bool {
        if self.occupancy() >= c.capacity as usize {
            return false;
        }
        // Queues and transports have no length: every part is at the end,
        // and there's always room behind the last one (issue #307: walking a
        // long line on every event made a run's time grow with its square).
        // No spacing (a path with only a travel time): always room.
        if no_length(c) || c.spacing == 0.0 {
            return true;
        }
        match self.positions(c, now).last() {
            None => true,
            Some(last) => last >= c.spacing - EPS,
        }
    }

    /// The head is at the end and may go on. A live gate isn't known here:
    /// ask `Sim::head_may_go`.
    fn head_at_end(&self, c: &Conveyor, now: SimTime) -> bool {
        self.head_reached_end(c, now)
            && match self.gate {
                Gate::Open => true,
                Gate::Signal { released } | Gate::Match { released } => released > 0,
                Gate::Condition { open } => open,
                Gate::Live => unreachable!("a live gate is checked by Sim::head_may_go"),
            }
    }

    /// The head is at the end, held or not.
    fn head_reached_end(&self, c: &Conveyor, now: SimTime) -> bool {
        self.positions(c, now)
            .next()
            .is_some_and(|head| head >= c.length - EPS)
    }
}

/// The seconds a [`Timing`] gives a part. A formula that comes out below
/// zero, or isn't a number, gives zero, and `not_times` counts it.
fn time_for(
    timing: &Timing,
    part: &Part,
    now: SimTime,
    values: &[f64],
    rng: &mut Rng,
    not_times: &mut u64,
) -> f64 {
    match timing {
        Timing::Draw(d) => rng.sample(d),
        Timing::Formula(e) => {
            let v = e.eval(&part.attributes, part.entity, now, values, rng);
            if v >= 0.0 {
                v
            } else {
                *not_times += 1;
                0.0
            }
        }
    }
}

/// A connection without a length (a queue or a transport): its parts are
/// all at its end, one behind the other, and never move.
fn no_length(c: &Conveyor) -> bool {
    c.length == 0.0 && c.spacing == 0.0
}

/// Where a conveyor starts or ends, as a measure names it.
fn place(node: Node) -> Place {
    match node {
        Node::Source(i) => Place::Source(i),
        Node::Server(i) => Place::Server(i),
        Node::Sink(i) => Place::Sink(i),
    }
}

/// The earliest time at which something moving at `speed` has covered `meters`.
fn after(now: SimTime, meters: f64, speed: f64) -> SimTime {
    // Cut like a drawn time: a trip past `SimTime::LONGEST` ends after any run.
    let micros = (meters.max(0.0) / speed * 1e6)
        .ceil()
        .min(SimTime::LONGEST.as_micros() as f64);
    now + SimTime::from_micros(micros as i64)
}

/// A drawn time. A draw longer than `SimTime::LONGEST` (a typo like `1e14 min`, or
/// a distribution's far tail) ends after any run, so it's cut there: the results are
/// the same, and the clock can't overflow.
fn duration(seconds: f64) -> SimTime {
    SimTime::from_secs_f64(seconds.max(0.0).min(SimTime::LONGEST.as_secs_f64()))
}

/// When the run ends: warm-up plus run length.
fn run_end(spec: &Spec) -> SimTime {
    spec.experiment.warmup + spec.experiment.run_length
}

/// Runs one replication. `replication` (1-based) selects the random streams.
///
/// For models known to behave: see [`simulate_within`] for any other.
///
/// # Panics
///
/// When the clock stops moving ([`Stopped::Stuck`]).
pub fn simulate<O: Observer>(spec: &Spec, replication: u32, observer: &mut O) -> ReplicationResult {
    let limits = Limits {
        parts: u64::MAX,
        cancel: None,
    };
    simulate_within(spec, replication, observer, &limits)
        .unwrap_or_else(|stopped| panic!("the run stopped: {stopped:?}"))
}

/// Like [`simulate`], stopping when the run gets out of hand or is cancelled.
pub fn simulate_within<O: Observer>(
    spec: &Spec,
    replication: u32,
    observer: &mut O,
    limits: &Limits,
) -> Result<ReplicationResult, Stopped> {
    let mut sim = Sim::new(spec, replication, observer, limits);
    sim.run()?;
    Ok(sim.result())
}

/// Passes every event on, counting the parts in the model.
struct Counting<'a, O: Observer> {
    inner: &'a mut O,
    parts: u64,
}

impl<O: Observer> Observer for Counting<'_, O> {
    #[inline]
    fn record(&mut self, time: SimTime, event: TraceEvent) {
        match event.parts_in_model() {
            1 => self.parts += 1,
            -1 => self.parts -= 1,
            _ => {}
        }
        self.inner.record(time, event);
    }
}

/// What a vehicle is doing.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Phase {
    Idle,
    /// Travelling empty to pick parts up.
    ToPickup,
    /// Travelling empty to where it waits when idle (`park_at`); it takes a
    /// job once it's there.
    Parking,
    Loading,
    /// Loaded but not full, waiting where it loads for more parts.
    Waiting,
    Carrying,
    Unloading,
    /// Failed, until its repair.
    Down,
}

/// One trip of a vehicle: the parts it claimed at one transport's start,
/// each with when it got on the transport.
struct Job {
    conveyor: usize,
    /// When the vehicle was sent for the parts.
    started: SimTime,
    parts: Vec<(Part, SimTime)>,
    /// Parts on board (the first ones of `parts`), then parts unloaded.
    loaded: usize,
    unloaded: usize,
    /// It leaves by then if it isn't full (set once it has loaded what was there).
    wait_until: Option<SimTime>,
}

struct VehicleFailure {
    uptime_rng: Rng,
    downtime_rng: Rng,
    remaining: SimTime,
    running_since: Option<SimTime>,
    generation: u64,
}

struct VehicleState {
    /// Where it is, or where it's going.
    at: Node,
    phase: Phase,
    job: Option<Job>,
    failures: Vec<VehicleFailure>,
    /// A failure that came during a job: it happens once the job is done.
    due: Option<usize>,
    /// Bumped to cancel a pending wait for more parts.
    wait_generation: u64,
}

impl VehicleState {
    fn busy(&self) -> bool {
        !matches!(self.phase, Phase::Idle | Phase::Down)
    }
}

struct FleetState {
    vehicles: Vec<VehicleState>,
    handling_rng: Rng,
    /// Trips with parts, and the parts they delivered.
    trips: u64,
    delivered: u64,
    failure_count: u64,
    off_shift: bool,
    /// The shift ended then, but it's still carrying the parts that were
    /// waiting for it at that moment.
    closing: Option<SimTime>,
    /// Vehicles on duty now: all, or fewer during breaks taken in turn
    /// (#315). No more than these are sent out; one on a trip when its
    /// break comes finishes the trip first.
    on_duty: usize,
    /// Vehicles on break while on shift.
    on_break: TimeAverage,
    busy: TimeAverage,
    empty: TimeAverage,
    failed: TimeAverage,
    off: TimeAverage,
}

struct LineState {
    generation: u64,
    /// The takt is up and it's waiting for a station, since then.
    waiting_since: Option<SimTime>,
    /// Moving on now: its stations may release their parts.
    moving: bool,
    moves: u64,
    stops: u64,
    stopped: TimeAverage,
    /// Whether every station is on shift: the line's working time.
    on: TimeAverage,
    stopped_by: Vec<u64>,
}

struct ResourceState {
    in_use: u32,
    /// Units on duty now: the capacity, or its value at this time of day.
    capacity: u32,
    off_shift: bool,
    /// The shift is over, but units still go to work in hand.
    closing: bool,
    overtime: TimeAverage,
    /// Units on duty while in overtime (for costs).
    overtime_units: TimeAverage,
    busy: TimeAverage,
    off: TimeAverage,
    /// Units that walk (`walks:`): where each is, and whether it's free.
    units: Vec<WalkingUnit>,
    /// Meters walked since the warm-up, and units walking.
    walked: f64,
    walking: TimeAverage,
}

#[derive(Debug, Clone, Copy)]
struct WalkingUnit {
    /// The server it's at, or walking to.
    at: usize,
    free: bool,
    /// When it gets there.
    until: SimTime,
}

struct Sim<'a, O: Observer> {
    spec: &'a Spec,
    replication: u32,
    observer: Counting<'a, O>,
    /// The most parts in the model at once, and whether to stop.
    most_parts: u64,
    cancel: Option<&'a AtomicBool>,
    /// A restocking source ordered more than that.
    ordered_too_many: bool,
    now: SimTime,
    end: SimTime,
    events: EventList,
    next_part: PartId,
    /// Parts carried by others (#223), by the id of the part carrying them.
    riders: std::collections::HashMap<PartId, Vec<Part>>,
    /// What a part's attributes start as.
    default_attributes: [f64; MAX_ATTRIBUTES],
    /// Per resource: its place in `Part::carrying`, if parts carry it.
    carried: Vec<Option<usize>>,
    sources: Vec<SourceState>,
    servers: Vec<ServerState>,
    conveyors: Vec<ConveyorState>,
    resources: Vec<ResourceState>,
    /// Servers waiting for resource units, in the order they started waiting.
    resource_queue: VecDeque<usize>,
    /// Repairs (server, failure) waiting for resource units, in the order
    /// they started waiting. They go before the servers waiting for parts.
    repair_queue: VecDeque<(usize, usize)>,
    /// A part that gave up is entering its `on_give_up` connection: it
    /// doesn't leave the object it came from again, for measures.
    rerouting: bool,
    /// Per server and slot: the walking units (resource, unit) it holds.
    /// Made as slots first hold some, like the slots.
    walkers: Vec<Vec<Vec<(usize, usize)>>>,
    /// Per conveyor: restocking sources that check after each part leaves it.
    restockers: Vec<Vec<usize>>,
    /// Some server or resource is finishing work after its shift.
    closing: bool,
    fleets: Vec<FleetState>,
    lines: Vec<LineState>,
    /// Per server: the paced line it's a station of.
    line_of: Vec<Option<usize>>,
    sink_exited: Vec<u64>,
    sink_times: Vec<Tally>,
    /// Per sink, per part type: parts that exited and their times in system.
    sink_by_type: Vec<Vec<(u64, Tally)>>,
    /// Per sink, of the parts that exited: the times spent (value-added, other
    /// processing, travel), then the costs (value-added, other processing,
    /// travel, waiting).
    sink_spent: Vec<[Tally; 7]>,
    /// Costs charged to parts since the warm-up ([`Spec::part_costs`]).
    charged: f64,
    totals: Totals,
    /// The model's own measures.
    measuring: Tracker<'a>,
    /// The model's variables, and their averages over time.
    variables: Vec<f64>,
    variable_averages: Vec<FloatAverage>,
    /// Each variable's path over the whole run (#318).
    variable_paths: Vec<Path>,
    /// Each `track` measure's path over the whole run, like `tracks`.
    track_paths: Vec<Path>,
    /// The measures that follow a formula over time: (measure, its average).
    tracks: Vec<(usize, Tracked)>,
    /// Held queues whose condition reads the objects' state: they look
    /// again after every event.
    reading_gates: Vec<usize>,
    /// For held queues' conditions, which draw nothing (validated).
    hold_rng: Rng,
    /// By conveyor: held until a condition that reads the clock.
    clock_gates: Vec<bool>,
    /// What may have changed since the last sample: only that is sampled
    /// after an event, so an event costs the same in a model of 10 objects
    /// or 10,000.
    dirty: Dirty,
}

#[derive(Default)]
struct Dirty {
    /// Sample everything next time (the start, a shift change, the end).
    all: bool,
    sources: Marks,
    servers: Marks,
    /// Servers that may be waiting for resources: looked at after every
    /// event while they are, since another server taking or returning units
    /// changes which ones they're short of.
    waits: Marks,
    conveyors: Marks,
    fleets: Marks,
    resources: Marks,
}

/// Which objects of a kind to sample, each once.
#[derive(Default)]
struct Marks {
    list: Vec<usize>,
    marked: Vec<bool>,
}

impl Marks {
    fn new(objects: usize) -> Self {
        Marks {
            list: Vec::new(),
            marked: vec![false; objects],
        }
    }

    fn mark(&mut self, object: usize) {
        if !self.marked[object] {
            self.marked[object] = true;
            self.list.push(object);
        }
    }

    fn mark_all(&mut self) {
        (0..self.marked.len()).for_each(|object| self.mark(object));
    }
}

impl<'a, O: Observer> Sim<'a, O> {
    /// Whether the run has more parts than it may, or orders more.
    fn too_many_parts(&self) -> bool {
        self.ordered_too_many || self.observer.parts > self.most_parts
    }

    /// The run was cancelled.
    fn cancelled(&self) -> bool {
        self.cancel.is_some_and(|c| c.load(Ordering::Relaxed))
    }

    /// Why the run stops at the limit on parts: the connection that holds
    /// the most says where they pile up.
    fn overflow(&self) -> Stopped {
        let (fullest, parts) = self
            .conveyors
            .iter()
            .map(ConveyorState::occupancy)
            .enumerate()
            .max_by_key(|&(c, n)| (n, std::cmp::Reverse(c)))
            .unwrap_or_default();
        Stopped::TooManyParts {
            at: self.now,
            limit: self.most_parts,
            fullest: (parts > 0).then_some((fullest, parts as u64)),
        }
    }

    fn run(&mut self) -> Result<(), Stopped> {
        self.events.schedule(self.end, Event::RunEnd);
        // Held queues whose condition holds from the start are open.
        self.variables_changed();
        if self.spec.experiment.warmup > SimTime::ZERO {
            self.events
                .schedule(self.spec.experiment.warmup, Event::WarmupEnd);
        }
        // Who is off shift at time 0, and when each schedule next changes.
        for (i, schedule) in self.spec.schedules.iter().enumerate() {
            let on = schedule.is_on(SimTime::ZERO);
            for (s, spec) in self.spec.sources.iter().enumerate() {
                if spec.schedule == Some(i) {
                    self.sources[s].off_shift = !on;
                }
            }
            for (s, spec) in self.spec.servers.iter().enumerate() {
                if spec.schedule == Some(i) {
                    self.servers[s].off_shift = !on;
                }
            }
            for (r, spec) in self.spec.resources.iter().enumerate() {
                if spec.schedule == Some(i) {
                    self.resources[r].off_shift = !on;
                }
            }
            for (f, spec) in self.spec.vehicles.iter().enumerate() {
                if spec.schedule == Some(i) {
                    self.fleets[f].off_shift = !on;
                }
            }
            if let Some(at) = schedule.next_change(SimTime::ZERO) {
                self.events
                    .schedule(at, Event::ScheduleChange { schedule: i });
            }
        }
        // When each capacity by time of day first changes.
        for (server, s) in self.spec.servers.iter().enumerate() {
            if let Some(at) = s
                .capacity_by_time
                .as_ref()
                .and_then(|p| p.next_change(SimTime::ZERO))
            {
                self.events.schedule(at, Event::ServerCapacity { server });
            }
        }
        for (resource, r) in self.spec.resources.iter().enumerate() {
            if let Some(at) = r
                .capacity_by_time
                .as_ref()
                .and_then(|p| p.next_change(SimTime::ZERO))
            {
                self.events
                    .schedule(at, Event::ResourceCapacity { resource });
            }
        }
        for (fleet, f) in self.spec.vehicles.iter().enumerate() {
            if let Some(at) = f.breaks.as_ref().and_then(|p| p.next_change(SimTime::ZERO)) {
                self.events.schedule(at, Event::FleetCapacity { fleet });
            }
        }
        self.stock_queues();
        for source in 0..self.spec.sources.len() {
            if let Arrivals::Restock(r) = &self.spec.sources[source].arrivals {
                // Restocking sources check their stock at once, and order
                // whatever the time; deliveries wait for a shift.
                match r.review_every {
                    Some(_) => self
                        .events
                        .schedule(SimTime::ZERO, Event::Review { source }),
                    None => self.review(source),
                }
            } else if !self.sources[source].off_shift {
                self.first_arrival(source);
            }
        }
        for server in 0..self.spec.servers.len() {
            self.update_failure_clocks(server);
        }
        for fleet in 0..self.fleets.len() {
            for vehicle in 0..self.fleets[fleet].vehicles.len() {
                self.update_vehicle_clocks(fleet, vehicle);
            }
        }
        for (line, l) in self.spec.lines.iter().enumerate() {
            self.events.schedule(
                l.takt,
                Event::Index {
                    line,
                    generation: 0,
                },
            );
        }

        // The state at time 0 (who is off shift, stock on hand...), so the
        // time before the first event counts with it, not with zeros.
        self.sample_state();
        // Events since the clock last moved (#375).
        let mut at_once = 0u64;
        while let Some((time, event)) = self.events.pop() {
            debug_assert!(time >= self.now);
            at_once = if time > self.now { 0 } else { at_once + 1 };
            self.now = time;
            if self.too_many_parts() {
                return Err(self.overflow());
            }
            if at_once > MOST_AT_ONCE {
                return Err(Stopped::Stuck { at: self.now });
            }
            if self.cancelled() {
                return Err(Stopped::Cancelled);
            }
            match event {
                Event::RunEnd => break,
                Event::WarmupEnd => self.reset_statistics(),
                Event::Arrival { source, generation } => {
                    if self.sources[source].arrival_generation == generation {
                        self.arrival(source);
                    }
                }
                Event::ScheduleChange { schedule } => {
                    self.dirty.all = true;
                    self.schedule_change(schedule);
                }
                Event::ServerCapacity { server } => {
                    let profile = self.spec.servers[server].capacity_by_time.as_ref();
                    if let Some(at) = profile.and_then(|p| p.next_change(self.now)) {
                        self.events.schedule(at, Event::ServerCapacity { server });
                    }
                    self.refresh_server_capacity(server);
                }
                Event::ResourceCapacity { resource } => {
                    let profile = self.spec.resources[resource].capacity_by_time.as_ref();
                    if let Some(at) = profile.and_then(|p| p.next_change(self.now)) {
                        self.events
                            .schedule(at, Event::ResourceCapacity { resource });
                    }
                    if self.refresh_resource_capacity(resource) {
                        self.serve_resource_queue();
                    }
                }
                Event::FleetCapacity { fleet } => {
                    let profile = self.spec.vehicles[fleet]
                        .breaks
                        .as_ref()
                        .expect("only fleets with breaks change");
                    if let Some(at) = profile.next_change(self.now) {
                        self.events.schedule(at, Event::FleetCapacity { fleet });
                    }
                    let on_duty = profile.at(self.now) as usize;
                    let rose = on_duty > self.fleets[fleet].on_duty;
                    self.fleets[fleet].on_duty = on_duty;
                    self.dirty.fleets.mark(fleet);
                    if rose {
                        self.dispatch(fleet);
                    }
                }
                Event::ReachEnd {
                    conveyor,
                    generation,
                } => {
                    if self.conveyors[conveyor].generation == generation {
                        let head = self.conveyors[conveyor].belt[0].part.id;
                        self.observer.record(
                            self.now,
                            TraceEvent::ReachedEnd {
                                part: head,
                                conveyor,
                            },
                        );
                        self.conveyors[conveyor].head_arrived = Some(self.now);
                        if !self.spec.conveyors[conveyor].accumulating {
                            // The whole belt stops until the head leaves
                            // (at once, if the next object takes it now).
                            self.conveyors[conveyor].stopped_at = Some(self.now);
                        }
                        self.head_at_end(conveyor);
                    }
                }
                Event::EntryCheck { conveyor } => self.entry_check(conveyor),
                Event::BatchDue { server, since } => {
                    if self.servers[server].staged_at == Some(since) {
                        self.servers[server].batch_due = true;
                        self.request_pull(server);
                    }
                }
                Event::HoldCheck { conveyor } => {
                    self.conveyors[conveyor].clock_check_due = false;
                    self.kick(conveyor);
                }
                Event::ProcessDone {
                    server,
                    slot,
                    generation,
                } => {
                    if self.servers[server].slot_generation[slot] == generation {
                        self.process_done(server, slot);
                    }
                }
                Event::Failure {
                    server,
                    mode,
                    generation,
                } => {
                    if self.servers[server].failures[mode].generation == generation {
                        self.fail(server, mode);
                    }
                }
                Event::Repair { server, mode } => self.repair(server, mode),
                Event::Pull { server } => self.pull(server),
                Event::Delivery { source, parts } => self.delivery(source, parts),
                Event::Vehicle { fleet, vehicle } => self.vehicle_step(fleet, vehicle),
                // Units got to a server: its part starts (time averages change).
                Event::Walked { server } => self.mark_server(server),
                Event::VehicleWait {
                    fleet,
                    vehicle,
                    generation,
                } => {
                    let v = &self.fleets[fleet].vehicles[vehicle];
                    if v.wait_generation == generation && v.phase == Phase::Waiting {
                        self.depart(fleet, vehicle);
                    }
                }
                Event::VehicleFailure {
                    fleet,
                    vehicle,
                    mode,
                    generation,
                } => {
                    if self.fleets[fleet].vehicles[vehicle].failures[mode].generation == generation
                    {
                        self.vehicle_failure_due(fleet, vehicle, mode);
                    }
                }
                Event::VehicleRepair {
                    fleet,
                    vehicle,
                    mode,
                } => self.repair_vehicle(fleet, vehicle, mode),
                Event::Index { line, generation } => {
                    if self.lines[line].generation == generation {
                        self.takt_up(line);
                    }
                }
                Event::GiveUp { conveyor, part } => self.give_up(conveyor, part),
                Event::Review { source } => {
                    self.review(source);
                    if let Arrivals::Restock(Restock {
                        review_every: Some(every),
                        ..
                    }) = &self.spec.sources[source].arrivals
                    {
                        self.events
                            .schedule(self.now + *every, Event::Review { source });
                    }
                }
            }
            if self.closing {
                self.finish_overtime();
                self.closing = self.servers.iter().any(|s| s.closing)
                    || self.resources.iter().any(|r| r.closing);
            }
            // What the objects hold may have changed: held queues that read
            // it look again.
            for i in 0..self.reading_gates.len() {
                self.kick(self.reading_gates[i]);
            }
            self.sample_state();
        }
        // The end: every time average up to the same instant.
        self.dirty.all = true;
        self.sample_state();
        Ok(())
    }
}
