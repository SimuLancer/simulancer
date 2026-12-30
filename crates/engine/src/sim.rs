//! One replication of a model.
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

use std::cmp::Reverse;
use std::collections::{BinaryHeap, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};

use crate::SimTime;
use crate::events::{Event, EventList};
use crate::limits::{Limits, MOST_AT_ONCE, Stopped};
use crate::measuring::{NO_STARTS, Starts, Tracker};
use crate::results::{
    ConveyorResult, FleetResult, FloatAverage, Histogram, LineResult, Path, ReplicationResult,
    ResourceResult, ServerResult, SinkResult, SourceResult, Tally, TimeAverage, Totals, Tracked,
    TypeResult, VariableResult,
};
use crate::rng::Rng;
use crate::spec::{
    Arrivals, CapacityProfile, Conveyor, Distribution, Expr, FailureClock, Hold, InputRule,
    KitCount, MAX_ATTRIBUTES, MAX_CARRIED, MeasureKind, Node, OnFailure, OrderQuantity, Place,
    QueueOrder, Reading, Restock, Routing, ServerKind, SetTarget, Spec, Timing, Uptime,
    WhenBlocked,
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

/// The factor on the day of `t`: 1 without a `day_factor`.
fn factor_on(factors: &[f64], t: SimTime) -> f64 {
    if factors.is_empty() {
        return 1.0;
    }
    let day = (t.as_secs_f64() / 86_400.0).floor() as usize;
    factors[day.min(factors.len() - 1)]
}

/// Parts a source would be expected to send between two times at its rate,
/// with nothing in its way: the mean time between arrivals, or the rate
/// by time of day times the day's `day_factor`, times the mean group. None
/// for restocking and replayed times (a replayed arrival comes late, it
/// isn't lost).
fn expected_arrivals(
    source: &crate::spec::Source,
    factors: &[f64],
    from: SimTime,
    to: SimTime,
) -> f64 {
    if factors.is_empty() {
        return expected_at_rate(source, from, to);
    }
    // Day by day, each at its own factor.
    const DAY: i64 = 86_400_000_000;
    let mut total = 0.0;
    let mut t = from;
    while t < to {
        let midnight = SimTime::from_micros((t.as_micros().div_euclid(DAY) + 1) * DAY);
        let until = midnight.min(to);
        total += expected_at_rate(source, t, until) * factor_on(factors, t);
        t = until;
    }
    total
}

/// [`expected_arrivals`] without a `day_factor`.
fn expected_at_rate(source: &crate::spec::Source, from: SimTime, to: SimTime) -> f64 {
    let (from, to) = (from.as_secs_f64(), to.as_secs_f64());
    let arrivals = match &source.arrivals {
        Arrivals::Interarrival(d) => {
            let mean = d.mean();
            if mean > 0.0 { (to - from) / mean } else { 0.0 }
        }
        Arrivals::Profile {
            periods, weekly, ..
        } => Arrivals::expected_between(periods, *weekly, from, to),
        Arrivals::Restock(_) | Arrivals::Trace(_) => 0.0,
    };
    arrivals * source.group.as_ref().map_or(1.0, |g| g.mean())
}

/// Whether a held queue's condition can change without a variable
/// changing: it reads the clock, the part at the front, or the objects'
/// state.
fn live_condition(e: &Expr) -> bool {
    e.any(&mut |x| {
        matches!(
            x,
            Expr::Now
                | Expr::Calendar { .. }
                | Expr::Attribute(_)
                | Expr::IsType(_)
                | Expr::Lookup { .. }
                | Expr::Reading(_)
        )
    })
}

/// A connection without a length (a queue or a transport): its parts are
/// all at its end, one behind the other, and never move.
fn no_length(c: &Conveyor) -> bool {
    c.length == 0.0 && c.spacing == 0.0
}

/// The earliest time at which something moving at `speed` has covered `meters`.
/// Where a conveyor starts or ends, as a measure names it.
fn place(node: Node) -> Place {
    match node {
        Node::Source(i) => Place::Source(i),
        Node::Server(i) => Place::Server(i),
        Node::Sink(i) => Place::Sink(i),
    }
}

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

/// The uptime until a failure's next occurrence: a time, or a number of parts.
fn draw_uptime(rng: &mut Rng, uptime: &Uptime) -> (SimTime, u32) {
    match uptime {
        Uptime::Time(d) => (duration(rng.sample(d)), 0),
        Uptime::Parts(c) => (SimTime::ZERO, rng.count(c)),
    }
}

/// Picks the conveyor a part ready to leave will take (see the module docs).
fn pick_output(
    routing: &Routing,
    outputs: &[usize],
    part: &Part,
    now: SimTime,
    variables: &[f64],
    rng: &mut Rng,
    next: &mut usize,
) -> Target {
    match routing {
        Routing::Single => Some(outputs[0]),
        Routing::ByType(routes) => {
            Some(routes[part.entity].expect("validated: every type that gets here has a route"))
        }
        Routing::ByCondition(routes) => routes
            .iter()
            .find(|(when, _)| {
                when.as_ref().is_none_or(|w| {
                    w.eval(&part.attributes, part.entity, now, variables, rng) != 0.0
                })
            })
            .map(|&(_, c)| c),
        Routing::Probability(weights) => {
            let u = 1.0 - rng.open01(); // [0, 1)
            let mut cumulative = 0.0;
            for (&c, w) in outputs.iter().zip(weights) {
                cumulative += w;
                if u < cumulative {
                    return Some(c);
                }
            }
            outputs.last().copied() // rounding: weights sum to 1 within float error
        }
        Routing::RoundRobin => {
            let c = outputs[*next % outputs.len()];
            *next = (*next + 1) % outputs.len();
            Some(c)
        }
        Routing::FirstAvailable | Routing::ShortestQueue | Routing::Among { .. } => None,
    }
}

/// The share of time something with this much time off shift could work,
/// to turn shares of all time into shares of working time. Never zero, so
/// something always off shift reports 0 rather than NaN.
fn working_share(off_shift: f64) -> f64 {
    (1.0 - off_shift).max(1e-12)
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
    /// Per sink: value-added, other processing and travel time of exited parts.
    /// Per sink: the times spent (value-added, other processing, travel),
    /// then the costs (value-added, other processing, travel, waiting).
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
    fn new(spec: &'a Spec, replication: u32, observer: &'a mut O, limits: &Limits<'a>) -> Self {
        let seed = spec.experiment.seed;
        let stream = |name: String| Rng::stream(seed, replication, &name);
        let sources = spec
            .sources
            .iter()
            .map(|s| SourceState {
                rng: stream(format!("source/{}/interarrival", s.name)),
                routing_rng: stream(format!("source/{}/routing", s.name)),
                type_rng: stream(format!("source/{}/type", s.name)),
                thinning_rng: stream(format!("source/{}/thinning", s.name)),
                // Below zero counts as zero.
                day_factors: spec.day_factors(s).map(|f| f.max(0.0)).collect(),
                group_rng: stream(format!("source/{}/group", s.name)),
                sets_rng: stream(format!("source/{}/sets", s.name)),
                next_output: 0,
                held: VecDeque::new(),
                off_shift: false,
                arrival_generation: 0,
                trace_next: 0,
                replay_row: None,
                trace_due: None,
                created: 0,
                created_total: 0,
                lost: 0,
                blocked: TimeAverage::default(),
                held_back: 0.0,
                holding: false,
                held_since: SimTime::ZERO,
                on_order: 0,
                on_order_avg: TimeAverage::default(),
                orders: 0,
                lead_rng: stream(format!("source/{}/lead_time", s.name)),
                pending: VecDeque::new(),
            })
            .collect();
        let servers = spec
            .servers
            .iter()
            .map(|s| {
                let failures = s
                    .failures
                    .iter()
                    .map(|f| {
                        let mut uptime_rng =
                            stream(format!("server/{}/failure/{}/uptime", s.name, f.name));
                        let (remaining, parts_left) = draw_uptime(&mut uptime_rng, &f.uptime);
                        FailureState {
                            by_parts: matches!(f.uptime, Uptime::Parts(_)),
                            parts_left,
                            uptime_rng,
                            downtime_rng: stream(format!(
                                "server/{}/failure/{}/downtime",
                                s.name, f.name
                            )),
                            remaining,
                            running_since: None,
                            generation: 0,
                        }
                    })
                    .collect();
                ServerState {
                    rng: stream(format!("server/{}/process", s.name)),
                    routing_rng: stream(format!("server/{}/routing", s.name)),
                    next_output: 0,
                    next_input: 0,
                    pull_pending: false,
                    slots: Slots::default(),
                    capacity: s.capacity as usize,
                    slot_generation: Vec::new(),
                    not_times: 0,
                    blocked_order: VecDeque::new(),
                    split_rest: Vec::new(),
                    set_up_for: Vec::new(),
                    changeover_rng: stream(format!("server/{}/changeover", s.name)),
                    changeovers: 0,
                    setup_time: 0.0,
                    split_rng: stream(format!("server/{}/split", s.name)),
                    sets_rng: stream(format!("server/{}/sets", s.name)),
                    waiting_for_resources: false,
                    waiting_on: s
                        .resources_used()
                        .into_iter()
                        .map(|r| (r, TimeAverage::default()))
                        .collect(),
                    waiting_on_several: TimeAverage::default(),
                    staging: Vec::new(),
                    staged_at: None,
                    kit_group: None,
                    kit_counts: None,
                    kit_rng: stream(format!("server/{}/kit", s.name)),
                    batch_due: false,
                    waiting: TimeAverage::default(),
                    parts: TimeAverage::default(),
                    failures,
                    down_for: None,
                    off_shift: false,
                    closing: false,
                    open: s
                        .capacity_by_time
                        .as_ref()
                        .map_or(s.capacity, |p| p.at(SimTime::ZERO))
                        as usize,
                    overtime: TimeAverage::default(),
                    overtime_units: TimeAverage::default(),
                    off: TimeAverage::default(),
                    processed: 0,
                    failure_count: 0,
                    preempted: 0,
                    scrapped: 0,
                    down_since: SimTime::ZERO,
                    stops: Tally::default(),
                    busy: TimeAverage::default(),
                    blocked: TimeAverage::default(),
                    failed: TimeAverage::default(),
                }
            })
            .collect();
        let conveyors = spec
            .conveyors
            .iter()
            .map(|c| ConveyorState {
                belt: VecDeque::new(),
                generation: 0,
                upstream_waiting: false,
                head_arrived: None,
                entered: 0,
                time: Tally::default(),
                time_by_type: vec![Tally::default(); spec.entities.len()],
                // Queues: the waits; transports: the waits for pickup.
                times: (c.is_queue() || c.transport_by().is_some()).then(Histogram::default),
                within_target: 0,
                gave_up: 0,
                within_target_by_type: vec![0; spec.entities.len()],
                gave_up_by_type: vec![0; spec.entities.len()],
                patience_rng: stream(format!("queue/{}/patience", c.name)),
                not_times: 0,
                departed_total: 0,
                pickup: VecDeque::new(),
                in_transit: 0,
                pickup_wait: Tally::default(),
                requeued: Tally::default(),
                parts: TimeAverage::default(),
                full: TimeAverage::default(),
                empty: TimeAverage::default(),
                stopped_at: None,
                clock_check_due: false,
                gate: match &c.hold {
                    None => Gate::Open,
                    Some(Hold::Signal { .. }) => Gate::Signal { released: 0 },
                    Some(Hold::Match(_)) => Gate::Match { released: 0 },
                    Some(Hold::Condition(e)) if live_condition(e) => Gate::Live,
                    // Set from the variables' starting values in `run`.
                    Some(Hold::Condition(_)) => Gate::Condition { open: false },
                },
            })
            .collect();
        let experiment = &spec.experiment;
        Sim {
            spec,
            replication,
            observer: Counting {
                inner: observer,
                parts: 0,
            },
            most_parts: limits.parts,
            cancel: limits.cancel,
            ordered_too_many: false,
            now: SimTime::ZERO,
            end: experiment.warmup + experiment.run_length,
            events: EventList::default(),
            next_part: 0,
            riders: std::collections::HashMap::new(),
            carried: {
                let taken = |r: usize| {
                    spec.servers
                        .iter()
                        .any(|s| s.takes.iter().any(|t| t.0 == r))
                };
                let mut next = 0;
                (0..spec.resources.len())
                    .map(|r| {
                        taken(r).then(|| {
                            next += 1;
                            next - 1
                        })
                    })
                    .collect()
            },
            default_attributes: {
                let mut values = [0.0; MAX_ATTRIBUTES];
                for (v, a) in values.iter_mut().zip(&spec.attributes) {
                    *v = a.default;
                }
                values
            },
            sources,
            servers,
            conveyors,
            resources: spec
                .resources
                .iter()
                .map(|r| ResourceState {
                    in_use: 0,
                    capacity: r
                        .capacity_by_time
                        .as_ref()
                        .map_or(r.capacity, |p| p.at(SimTime::ZERO)),
                    off_shift: false,
                    closing: false,
                    overtime: TimeAverage::default(),
                    overtime_units: TimeAverage::default(),
                    busy: TimeAverage::default(),
                    off: TimeAverage::default(),
                    units: r.walks.as_ref().map_or(Vec::new(), |w| {
                        vec![
                            WalkingUnit {
                                at: w.home,
                                free: true,
                                until: SimTime::ZERO,
                            };
                            r.capacity as usize
                        ]
                    }),
                    walked: 0.0,
                    walking: TimeAverage::default(),
                })
                .collect(),
            walkers: vec![Vec::new(); spec.servers.len()],
            resource_queue: VecDeque::new(),
            repair_queue: VecDeque::new(),
            rerouting: false,
            closing: false,
            lines: spec
                .lines
                .iter()
                .map(|l| LineState {
                    generation: 0,
                    waiting_since: None,
                    moving: false,
                    moves: 0,
                    stops: 0,
                    stopped: TimeAverage::default(),
                    on: TimeAverage::default(),
                    stopped_by: vec![0; l.stations.len()],
                })
                .collect(),
            line_of: (0..spec.servers.len())
                .map(|s| spec.lines.iter().position(|l| l.stations.contains(&s)))
                .collect(),
            fleets: spec
                .vehicles
                .iter()
                .map(|f| FleetState {
                    vehicles: (0..f.count)
                        .map(|v| VehicleState {
                            at: f.home,
                            phase: Phase::Idle,
                            job: None,
                            failures: f
                                .failures
                                .iter()
                                .map(|failure| {
                                    let stream_of = |what: &str| {
                                        stream(format!(
                                            "vehicles/{}/{v}/failure/{}/{what}",
                                            f.name, failure.name
                                        ))
                                    };
                                    let mut uptime_rng = stream_of("uptime");
                                    let (remaining, _) =
                                        draw_uptime(&mut uptime_rng, &failure.uptime);
                                    VehicleFailure {
                                        uptime_rng,
                                        downtime_rng: stream_of("downtime"),
                                        remaining,
                                        running_since: None,
                                        generation: 0,
                                    }
                                })
                                .collect(),
                            due: None,
                            wait_generation: 0,
                        })
                        .collect(),
                    handling_rng: stream(format!("vehicles/{}/handling", f.name)),
                    trips: 0,
                    delivered: 0,
                    failure_count: 0,
                    off_shift: false,
                    closing: None,
                    on_duty: f.breaks.as_ref().map_or(f.count, |p| p.at(SimTime::ZERO)) as usize,
                    on_break: TimeAverage::default(),
                    busy: TimeAverage::default(),
                    empty: TimeAverage::default(),
                    failed: TimeAverage::default(),
                    off: TimeAverage::default(),
                })
                .collect(),
            restockers: (0..spec.conveyors.len())
                .map(|c| {
                    (0..spec.sources.len())
                        .filter(|&s| {
                            matches!(&spec.sources[s].arrivals,
                                Arrivals::Restock(r) if r.queue == c && r.review_every.is_none())
                        })
                        .collect()
                })
                .collect(),
            sink_exited: vec![0; spec.sinks.len()],
            sink_times: vec![Tally::default(); spec.sinks.len()],
            sink_by_type: vec![vec![(0, Tally::default()); spec.entities.len()]; spec.sinks.len()],
            sink_spent: vec![Default::default(); spec.sinks.len()],
            charged: 0.0,
            totals: Totals::default(),
            measuring: Tracker::new(spec, stream("measures".to_string())),
            // The variables, then what formulas read of the objects' state.
            variables: spec
                .variables
                .iter()
                .map(|v| v.initial)
                .chain(spec.readings.iter().map(|_| 0.0))
                .collect(),
            variable_averages: spec
                .variables
                .iter()
                .map(|v| FloatAverage::new(v.initial))
                .collect(),
            variable_paths: spec
                .variables
                .iter()
                .map(|v| Path::new(spec.path_bins(), run_end(spec), v.initial))
                .collect(),
            track_paths: spec
                .measures
                .iter()
                .filter(|m| matches!(m.kind, MeasureKind::Track { .. }))
                .map(|_| Path::new(spec.path_bins(), run_end(spec), 0.0))
                .collect(),
            tracks: spec
                .measures
                .iter()
                .enumerate()
                .filter(|(_, m)| matches!(m.kind, MeasureKind::Track { .. }))
                .map(|(i, _)| (i, Tracked::default()))
                .collect(),
            reading_gates: spec
                .conveyors
                .iter()
                .enumerate()
                .filter(|(_, c)| match &c.hold {
                    Some(Hold::Condition(e)) => e.any(&mut |x| matches!(x, Expr::Reading(_))),
                    _ => false,
                })
                .map(|(i, _)| i)
                .collect(),
            hold_rng: stream("holds".to_string()),
            clock_gates: spec
                .conveyors
                .iter()
                .map(|c| match &c.hold {
                    Some(Hold::Condition(e)) => {
                        e.any(&mut |x| matches!(x, Expr::Now | Expr::Calendar { .. }))
                    }
                    _ => false,
                })
                .collect(),
            dirty: Dirty {
                all: true,
                sources: Marks::new(spec.sources.len()),
                servers: Marks::new(spec.servers.len()),
                waits: Marks::new(spec.servers.len()),
                conveyors: Marks::new(spec.conveyors.len()),
                fleets: Marks::new(spec.vehicles.len()),
                resources: Marks::new(spec.resources.len()),
            },
        }
    }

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

    // --- Sources ---

    fn arrival(&mut self, source: usize) {
        let spec = &self.spec.sources[source];
        // A replayed row (#316): the one just due, scheduled last.
        let row = spec
            .replay
            .as_ref()
            .map(|_| self.sources[source].trace_next - 1);
        let n = match (&spec.replay, row, &spec.group) {
            (Some(r), Some(row), _) if !r.quantities.is_empty() => r.quantities[row],
            (_, _, None) => 1,
            (_, _, Some(count)) => self.sources[source].group_rng.count(count),
        };
        self.sources[source].replay_row = row;
        self.deliver(source, n);
    }

    /// `n` new parts at a source get on in order; once one has to wait, the
    /// rest wait behind it (or, with `drop`, each that can't is lost). The
    /// next arrival time starts when the last has got on.
    fn deliver(&mut self, source: usize, n: u32) {
        let spec = self.spec;
        let source_spec = &spec.sources[source];
        for _ in 0..n {
            if self.too_many_parts() {
                return; // the run stops at the next event
            }
            let part = self.create_part(source);
            self.refresh_readings();
            let state = &mut self.sources[source];
            let target = pick_output(
                &source_spec.routing,
                &source_spec.outputs,
                &part,
                self.now,
                &self.variables,
                &mut state.routing_rng,
                &mut state.next_output,
            );
            if self.sources[source].held.is_empty()
                && self.try_send(part, target, &source_spec.outputs, &source_spec.routing)
            {
                continue;
            }
            match source_spec.when_blocked {
                WhenBlocked::Wait => {
                    self.dirty.sources.mark(source);
                    self.sources[source].held.push_back((part, target));
                }
                WhenBlocked::Drop => {
                    self.sources[source].lost += 1;
                    self.totals.lost += 1;
                    self.observer.record(
                        self.now,
                        TraceEvent::Lost {
                            part: part.id,
                            source,
                        },
                    );
                }
            }
        }
        match self.sources[source].held.front() {
            None => self.schedule_arrival(source),
            Some(&(_, target)) => self.wait_for(target, &source_spec.outputs),
        }
    }

    // --- Restocking ---

    /// Parts a queue starts with, at time 0.
    fn stock_queues(&mut self) {
        for conveyor in 0..self.spec.conveyors.len() {
            let Some((entity, n)) = self.spec.conveyors[conveyor].starts_with else {
                continue;
            };
            for _ in 0..n {
                if self.too_many_parts() {
                    return; // the run stops at its first event
                }
                let mut part = Part {
                    id: self.next_part,
                    created: self.now,
                    entity,
                    attributes: self.default_attributes,
                    carrying: [0; MAX_CARRIED],
                    starts: NO_STARTS,
                    spent: Spent::default(),
                    left: None,
                    group: None,
                };
                self.next_part += 1;
                self.totals.created += 1;
                self.passed(&mut part, None, Some(Place::Conveyor(conveyor)));
                self.observer.record(
                    self.now,
                    TraceEvent::Stocked {
                        part: part.id,
                        conveyor,
                        entity,
                    },
                );
                self.conveyors[conveyor].belt.push_back(OnBelt {
                    part,
                    pos: 0.0,
                    since: self.now,
                    entered: self.now,
                    fleet: 0,
                });
                self.conveyors[conveyor].entered += 1;
            }
            if n > 0 {
                self.schedule_reach_end(conveyor);
            }
        }
    }

    /// A restocking source checks its stock position and orders if it's at
    /// or below the reorder point.
    fn review(&mut self, source: usize) {
        let Arrivals::Restock(r) = &self.spec.sources[source].arrivals else {
            return;
        };
        let q = r.queue;
        let initial = self.spec.conveyors[q]
            .starts_with
            .map_or(0, |(_, n)| u64::from(n));
        let s = &self.sources[source];
        let mut position = (initial + s.created_total + s.on_order) as i64
            - self.conveyors[q].departed_total as i64;
        let reorder_point = i64::from(r.reorder_point);
        while position <= reorder_point {
            if self.sources[source].on_order > self.most_parts {
                self.ordered_too_many = true;
                return; // the run stops at the next event
            }
            let quantity = match r.quantity {
                OrderQuantity::Fixed(q) => i64::from(q),
                OrderQuantity::UpTo(level) => i64::from(level) - position,
            };
            if quantity <= 0 {
                return; // validated: up-to levels are above the reorder point
            }
            let s = &mut self.sources[source];
            self.dirty.sources.mark(source);
            s.on_order += quantity as u64;
            s.orders += 1;
            let lead = duration(s.lead_rng.sample(&r.lead_time));
            self.events.schedule(
                self.now + lead,
                Event::Delivery {
                    source,
                    parts: quantity as u32,
                },
            );
            position += quantity;
        }
    }

    /// An order arrives: delivered now, or at the next shift if off shift.
    fn delivery(&mut self, source: usize, parts: u32) {
        let s = &mut self.sources[source];
        self.dirty.sources.mark(source);
        s.on_order -= u64::from(parts);
        if s.off_shift {
            s.pending.push_back(parts);
        } else {
            self.deliver(source, parts);
        }
    }

    /// A new part at a source, its type drawn from the source's mix.
    fn create_part(&mut self, source: usize) -> Part {
        let creates = &self.spec.sources[source].creates;
        let replay = self.spec.sources[source]
            .replay
            .as_deref()
            .zip(self.sources[source].replay_row);
        let entity = if let Some((r, row)) = replay.filter(|(r, _)| !r.types.is_empty()) {
            r.types[row]
        } else if creates.len() == 1 {
            creates[0].0
        } else {
            // Drawn from the source's own stream, so adding a type elsewhere
            // doesn't change these draws.
            let u = 1.0 - self.sources[source].type_rng.open01(); // [0, 1)
            let mut cumulative = 0.0;
            creates
                .iter()
                .find(|(_, share)| {
                    cumulative += share;
                    u < cumulative
                })
                .unwrap_or(creates.last().expect("validated: at least one type"))
                .0
        };
        let mut part = Part {
            id: self.next_part,
            created: self.now,
            entity,
            attributes: self.default_attributes,
            carrying: [0; MAX_CARRIED],
            starts: NO_STARTS,
            spent: Spent::default(),
            left: None,
            group: None,
        };
        self.next_part += 1;
        self.sources[source].created += 1;
        self.sources[source].created_total += 1;
        self.totals.created += 1;
        self.observer.record(
            self.now,
            TraceEvent::Created {
                part: part.id,
                source,
                entity,
            },
        );
        // The file's attributes first, so the source's `sets` can read them.
        if let Some((r, row)) = replay {
            for (attribute, values) in &r.attributes {
                part.attributes[*attribute] = values[row];
            }
        }
        self.passed(&mut part, None, Some(Place::Source(source)));
        self.set_attributes(&mut part, Node::Source(source));
        part
    }

    /// A part moves out of `left` and into `entered`: the model's measures
    /// may start or stop its clocks, or count it.
    fn passed(&mut self, part: &mut Part, left: Option<Place>, entered: Option<Place>) {
        if !self.measuring.active {
            return;
        }
        if let Some(place) = left {
            self.refresh_readings();
            self.measuring.left(
                place,
                self.now,
                part.entity,
                &part.attributes,
                &self.variables,
                &mut part.starts,
            );
        }
        if let Some(place) = entered {
            self.measuring.entered(place, self.now, &mut part.starts);
        }
    }

    /// Applies the `sets` of a source or server to a part, in order: each
    /// formula sees the values set before it.
    fn set_attributes(&mut self, part: &mut Part, at: Node) {
        self.refresh_readings();
        let spec = self.spec;
        let (sets, signals, rng) = match at {
            Node::Source(i) => (
                &spec.sources[i].sets,
                &spec.sources[i].signals,
                &mut self.sources[i].sets_rng,
            ),
            Node::Server(i) => (
                &spec.servers[i].sets,
                &spec.servers[i].signals,
                &mut self.servers[i].sets_rng,
            ),
            // Sinks set only variables, which draw nothing from a stream of
            // their own: the hold stream stays unused.
            Node::Sink(i) => (
                &spec.sinks[i].sets,
                &spec.sinks[i].signals,
                &mut self.hold_rng,
            ),
        };
        let mut changed = false;
        for (target, formula) in sets {
            let value = formula.eval(
                &part.attributes,
                part.entity,
                self.now,
                &self.variables,
                rng,
            );
            match *target {
                SetTarget::Attribute(attribute) => {
                    part.attributes[attribute] = value;
                    self.observer.record(
                        self.now,
                        TraceEvent::Set {
                            part: part.id,
                            attribute,
                            value,
                        },
                    );
                }
                SetTarget::Variable(v) => {
                    self.variables[v] = value;
                    self.variable_averages[v].set(self.now, value);
                    self.variable_paths[v].set(self.now, value);
                    changed = true;
                }
            }
        }
        if changed {
            self.variables_changed();
        }
        for &signal in signals {
            self.signal(signal);
        }
    }

    // --- Holds and signals ---

    /// A signal came: each queue held for it lets the parts waiting now go,
    /// up to its `releases`.
    fn signal(&mut self, signal: usize) {
        for conveyor in 0..self.spec.conveyors.len() {
            let Some(Hold::Signal {
                signal: s,
                releases,
            }) = &self.spec.conveyors[conveyor].hold
            else {
                continue;
            };
            if *s != signal {
                continue;
            }
            let state = &mut self.conveyors[conveyor];
            let Gate::Signal { released } = &mut state.gate else {
                unreachable!("a signal hold has a signal gate");
            };
            let before = *released;
            let waiting = state.belt.len();
            *released = match releases {
                None => waiting,
                Some(n) => (before + *n as usize).min(waiting),
            };
            if before == 0 && *released > 0 {
                self.kick(conveyor);
            }
        }
    }

    /// Whether the head of `conveyor` is at its end and may go on.
    fn head_may_go(&self, conveyor: usize) -> bool {
        let c = &self.spec.conveyors[conveyor];
        let state = &self.conveyors[conveyor];
        match state.gate {
            Gate::Live => state.head_reached_end(c, self.now) && self.live_gate_open(conveyor),
            _ => state.head_at_end(c, self.now),
        }
    }

    /// A live gate's condition, for the part at the front now.
    fn live_gate_open(&self, conveyor: usize) -> bool {
        let Some(Hold::Condition(condition)) = &self.spec.conveyors[conveyor].hold else {
            unreachable!("a live gate holds until a condition");
        };
        let part = &self.conveyors[conveyor].belt[0].part;
        // Validated: a held queue's condition draws nothing, so any stream will do.
        let mut no_draws = Rng::from_seed(0);
        let values = self.values_now();
        let value = condition.eval(
            &part.attributes,
            part.entity,
            self.now,
            &values,
            &mut no_draws,
        );
        value != 0.0
    }

    /// The variables, then what formulas read of the objects' state now.
    fn values_now(&self) -> std::borrow::Cow<'_, [f64]> {
        if self.spec.readings.is_empty() {
            return std::borrow::Cow::Borrowed(&self.variables);
        }
        let n = self.spec.variables.len();
        let mut values = self.variables.clone();
        for (i, r) in self.spec.readings.iter().enumerate() {
            values[n + i] = self.reading(*r);
        }
        std::borrow::Cow::Owned(values)
    }

    /// Brings what formulas read of the objects' state up to date, after
    /// the variables.
    fn refresh_readings(&mut self) {
        let n = self.spec.variables.len();
        for (i, r) in self.spec.readings.iter().enumerate() {
            self.variables[n + i] = self.reading(*r);
        }
    }

    /// Something of an object's state, now.
    fn reading(&self, r: Reading) -> f64 {
        let count = |n: usize| n as f64;
        match r {
            Reading::Parts(Place::Server(s)) => self.servers[s].parts.current() as f64,
            Reading::Parts(Place::Conveyor(c)) => self.conveyors[c].parts.current() as f64,
            // Validated: formulas read the parts in servers and connections.
            Reading::Parts(Place::Source(_) | Place::Sink(_)) => 0.0,
            Reading::Busy(s) => {
                let slots = &self.servers[s].slots;
                count(slots.busy + slots.suspended)
            }
            Reading::Free(s) => {
                let server = &self.servers[s];
                if server.is_up() {
                    count(server.free_slots())
                } else {
                    0.0
                }
            }
            Reading::Capacity(s) => {
                let server = &self.servers[s];
                if server.off_shift {
                    0.0
                } else {
                    count(server.open)
                }
            }
            Reading::Down(s) => f64::from(u8::from(self.servers[s].down_for.is_some())),
            Reading::ResourceBusy(r) => f64::from(self.resources[r].in_use),
            Reading::ResourceFree(r) => {
                let resource = &self.resources[r];
                if resource.off_shift {
                    0.0
                } else {
                    f64::from(resource.capacity.saturating_sub(resource.in_use))
                }
            }
            Reading::ResourceCapacity(r) => {
                let resource = &self.resources[r];
                if resource.off_shift {
                    0.0
                } else {
                    f64::from(resource.capacity)
                }
            }
        }
    }

    /// A part waits at a live gate that reads the clock: look again at the
    /// next whole minute, since the clock may open it with nothing else
    /// happening.
    fn check_clock_gate_later(&mut self, conveyor: usize) {
        if !matches!(self.conveyors[conveyor].gate, Gate::Live)
            || !self.clock_gates[conveyor]
            || self.conveyors[conveyor].clock_check_due
        {
            return;
        }
        const MINUTE: i64 = 60_000_000;
        let next = (self.now.as_micros() / MINUTE + 1) * MINUTE;
        self.conveyors[conveyor].clock_check_due = true;
        self.events
            .schedule(SimTime::from_micros(next), Event::HoldCheck { conveyor });
    }

    /// Variables changed: held queues check their conditions again.
    fn variables_changed(&mut self) {
        for conveyor in 0..self.spec.conveyors.len() {
            if matches!(self.conveyors[conveyor].gate, Gate::Live) {
                self.kick(conveyor);
                continue;
            }
            let Some(Hold::Condition(condition)) = &self.spec.conveyors[conveyor].hold else {
                continue;
            };
            let open = condition.eval(&[], 0, self.now, &self.variables, &mut self.hold_rng) != 0.0;
            let Gate::Condition { open: was } = &mut self.conveyors[conveyor].gate else {
                unreachable!("a condition hold has a condition gate");
            };
            let opened = open && !*was;
            *was = open;
            if opened {
                self.kick(conveyor);
            }
        }
    }

    /// A held queue may let its head go now: if the head is already at the
    /// end, the next object gets it as if it had just arrived.
    fn kick(&mut self, conveyor: usize) {
        if self.conveyors[conveyor].head_reached_end(&self.spec.conveyors[conveyor], self.now) {
            self.head_at_end(conveyor);
        }
    }

    /// The first arrival of the run or of a shift: at once with a time
    /// between arrivals, drawn from the rate with a profile.
    fn first_arrival(&mut self, source: usize) {
        match self.spec.sources[source].arrivals {
            Arrivals::Interarrival(_) => {
                let generation = self.sources[source].arrival_generation;
                self.events
                    .schedule(self.now, Event::Arrival { source, generation });
            }
            Arrivals::Profile { .. } | Arrivals::Trace(_) => self.schedule_arrival(source),
            // Deliveries that waited for the shift come now.
            Arrivals::Restock(_) => {
                while let Some(parts) = self.sources[source].pending.pop_front() {
                    self.deliver(source, parts);
                }
            }
        }
    }

    fn schedule_arrival(&mut self, source: usize) {
        if self.sources[source].off_shift {
            return; // the next shift's start brings the next arrival
        }
        let at = match &self.spec.sources[source].arrivals {
            Arrivals::Restock(_) => return, // orders bring parts, not a clock
            Arrivals::Interarrival(d) => self.now + duration(self.sources[source].rng.sample(d)),
            // The next time in the data; one that went by while the source
            // was blocked comes at once, so none is lost.
            Arrivals::Trace(times) => {
                let s = &mut self.sources[source];
                let Some(&t) = times.get(s.trace_next) else {
                    s.trace_due = None;
                    return;
                };
                s.trace_next += 1;
                let at = duration(t).max(self.now);
                s.trace_due = Some(at);
                at
            }
            Arrivals::Profile {
                periods, weekly, ..
            } => {
                // Thinning: candidates at the highest rate, each kept with
                // probability rate(t) / highest rate.
                let s = &mut self.sources[source];
                let busiest = if s.day_factors.is_empty() {
                    1.0
                } else {
                    s.day_factors.iter().copied().fold(0.0, f64::max)
                };
                let max = periods.iter().map(|p| p.2).fold(0.0, f64::max) * busiest;
                if max <= 0.0 {
                    return; // never any arrivals
                }
                let candidate = Distribution::Exponential { mean: 1.0 / max };
                let mut t = self.now;
                let cancel = self.cancel;
                loop {
                    if cancel.is_some_and(|c| c.load(Ordering::Relaxed)) {
                        return; // the run stops at the next event
                    }
                    t += duration(s.rng.sample(&candidate));
                    if t >= self.end {
                        return;
                    }
                    let u = 1.0 - s.thinning_rng.open01(); // [0, 1)
                    if u * max
                        < Arrivals::rate_at(periods, *weekly, t) * factor_on(&s.day_factors, t)
                    {
                        break t;
                    }
                }
            }
        };
        let generation = self.sources[source].arrival_generation;
        self.events
            .schedule(at, Event::Arrival { source, generation });
    }

    // --- Schedules ---

    fn schedule_change(&mut self, schedule: usize) {
        let spec = self.spec;
        let on = spec.schedules[schedule].is_on(self.now);
        if let Some(at) = spec.schedules[schedule].next_change(self.now) {
            self.events.schedule(at, Event::ScheduleChange { schedule });
        }
        for source in 0..spec.sources.len() {
            if spec.sources[source].schedule != Some(schedule) {
                continue;
            }
            let s = &mut self.sources[source];
            s.off_shift = !on;
            if on {
                // The first arrival of the shift comes at its start (or, with
                // a rate profile, when the rate brings it); waiting
                // deliveries come now.
                if s.held.is_empty()
                    || matches!(spec.sources[source].arrivals, Arrivals::Restock(_))
                {
                    self.first_arrival(source);
                }
            } else {
                s.arrival_generation += 1;
            }
        }
        for server in 0..spec.servers.len() {
            if spec.servers[server].schedule != Some(schedule) {
                continue;
            }
            if on {
                if self.servers[server].closing {
                    // Still finishing the last shift's work: it never stopped.
                    self.servers[server].closing = false;
                    self.refresh_server_capacity(server);
                    continue;
                }
                self.refresh_server_capacity(server);
                self.observer
                    .record(self.now, TraceEvent::ShiftStarted { server });
                self.servers[server].off_shift = false;
                if self.servers[server].down_for.is_none() {
                    self.resume_slots(server);
                }
                self.update_failure_clocks(server);
                self.release_blocked(server);
            } else if spec.schedules[schedule].finish_work {
                self.servers[server].closing = true; // stops when the work in hand is done
                self.closing = true;
                if let Some(profile) = &spec.servers[server].capacity_by_time {
                    // The capacity may already have dropped for the night.
                    let open = self.capacity_before_now(profile) as usize;
                    let rose = open > self.servers[server].open;
                    self.servers[server].open = open;
                    self.mark_server(server);
                    if rose {
                        self.request_pull(server);
                    }
                }
            } else {
                self.stop_server(server);
            }
        }
        let mut freed = false;
        for r in 0..spec.resources.len() {
            if spec.resources[r].schedule == Some(schedule) {
                if on {
                    let res = &mut self.resources[r];
                    freed |= res.off_shift;
                    res.off_shift = false;
                    res.closing = false;
                    freed |= self.refresh_resource_capacity(r);
                } else if spec.schedules[schedule].finish_work {
                    if let Some(profile) = &spec.resources[r].capacity_by_time {
                        let before = self.capacity_before_now(profile);
                        freed |= before > self.resources[r].capacity;
                        self.resources[r].capacity = before;
                    }
                    self.resources[r].closing = true;
                    self.closing = true;
                } else {
                    self.resources[r].off_shift = true;
                }
            }
        }
        if freed {
            self.serve_resource_queue();
        }
        for fleet in 0..spec.vehicles.len() {
            if spec.vehicles[fleet].schedule != Some(schedule) {
                continue;
            }
            let fs = &mut self.fleets[fleet];
            if on {
                fs.off_shift = false;
                fs.closing = None;
            } else if spec.schedules[schedule].finish_work {
                fs.closing = Some(self.now);
            } else {
                fs.off_shift = true;
            }
            // Vehicles waiting for more parts leave with what they have.
            for vehicle in 0..self.fleets[fleet].vehicles.len() {
                if !on && self.fleets[fleet].vehicles[vehicle].phase == Phase::Waiting {
                    self.depart(fleet, vehicle);
                }
                self.update_vehicle_clocks(fleet, vehicle);
            }
            if on {
                self.dispatch(fleet);
            } else {
                self.close_fleet(fleet);
            }
        }
    }

    /// Opens or closes a server's slots to its capacity at this time of
    /// day. Closing never stops a part: a slot in use finishes it, and no new
    /// part starts until fewer are in use than are open. While finishing
    /// the work after a shift, it keeps the capacity it had at the shift's end.
    fn refresh_server_capacity(&mut self, server: usize) {
        let Some(profile) = &self.spec.servers[server].capacity_by_time else {
            return;
        };
        if self.servers[server].closing {
            return;
        }
        let open = profile.at(self.now) as usize;
        let rose = open > self.servers[server].open;
        self.servers[server].open = open;
        self.mark_server(server);
        if rose {
            self.request_pull(server);
        }
    }

    /// Puts a resource's units on duty to its capacity at this time of day
    /// (units in use beyond it finish their part first). Whether more are
    /// on duty than before.
    fn refresh_resource_capacity(&mut self, r: usize) -> bool {
        let Some(profile) = &self.spec.resources[r].capacity_by_time else {
            return false;
        };
        if self.resources[r].closing {
            return false;
        }
        let capacity = profile.at(self.now);
        let rose = capacity > self.resources[r].capacity;
        self.resources[r].capacity = capacity;
        self.dirty.resources.mark(r);
        rose
    }

    /// The capacity just before now, for something that keeps working after
    /// its shift: the shift's last capacity, not the night's.
    fn capacity_before_now(&self, profile: &CapacityProfile) -> u32 {
        profile.at(SimTime::from_micros(self.now.as_micros() - 1))
    }

    /// A server's shift ends: what it's processing pauses until the next one.
    fn stop_server(&mut self, server: usize) {
        self.mark_server(server);
        self.observer
            .record(self.now, TraceEvent::ShiftEnded { server });
        self.suspend_slots(server, OnFailure::Resume);
        let s = &mut self.servers[server];
        s.off_shift = true;
        s.closing = false;
        self.update_failure_clocks(server);
    }

    /// Servers and resources finishing their work after a shift stop once
    /// there's none left for them. Called after every event.
    fn finish_overtime(&mut self) {
        for server in 0..self.servers.len() {
            if self.servers[server].closing && !self.has_work(server) {
                self.stop_server(server);
            }
        }
        for r in 0..self.resources.len() {
            if self.resources[r].closing && self.resources[r].in_use == 0 {
                let needed = (0..self.spec.servers.len()).any(|s| {
                    self.spec.servers[s].needs.iter().any(|&(x, _)| x == r) && self.has_work(s)
                });
                if !needed {
                    let res = &mut self.resources[r];
                    res.closing = false;
                    res.off_shift = true;
                    self.dirty.resources.mark(r);
                }
            }
        }
    }

    /// Whether a server has work in hand: parts in it, or parts that can
    /// still come to it (on its way in, in an upstream object that's still
    /// working, or from a source still on shift).
    fn has_work(&self, server: usize) -> bool {
        let busy = |s: &ServerState| !s.staging.is_empty() || s.slots.in_use() > 0;
        if busy(&self.servers[server]) {
            return true;
        }
        let mut seen = vec![server];
        let mut stack = vec![server];
        while let Some(s) = stack.pop() {
            for &c in &self.spec.servers[s].inputs {
                if !self.conveyors[c].belt.is_empty() {
                    return true;
                }
                match self.spec.conveyors[c].from {
                    Node::Source(src) => {
                        let source = &self.sources[src];
                        // A source replaying arrival times has no shift: it
                        // counts as still sending only for a part due now,
                        // so its next arrival (after hours, or none left)
                        // doesn't keep the server working. A rate by time
                        // of day sends only while the rate is above zero.
                        let sending = match &self.spec.sources[src].arrivals {
                            Arrivals::Trace(_) => source.trace_due.is_some_and(|t| t <= self.now),
                            Arrivals::Profile {
                                periods, weekly, ..
                            } => {
                                !source.off_shift
                                    && Arrivals::rate_at(periods, *weekly, self.now)
                                        * factor_on(&source.day_factors, self.now)
                                        > 0.0
                            }
                            _ => !source.off_shift,
                        };
                        if sending || !source.held.is_empty() {
                            return true;
                        }
                    }
                    Node::Server(up) if !seen.contains(&up) => {
                        let state = &self.servers[up];
                        if !state.off_shift && busy(state) {
                            return true;
                        }
                        seen.push(up);
                        stack.push(up);
                    }
                    _ => {}
                }
            }
        }
        false
    }

    /// Pauses every part being processed (a failure, or the end of a shift).
    fn suspend_slots(&mut self, server: usize, how: OnFailure) {
        self.mark_server(server);
        let now = self.now;
        let s = &mut self.servers[server];
        for slot in 0..s.slots.len() {
            if let Slot::Busy {
                part,
                finish,
                total,
                holds,
            } = s.slots[slot]
            {
                let remaining = match how {
                    OnFailure::Resume => finish - now,
                    OnFailure::Restart => total,
                    OnFailure::Scrap => unreachable!("scrapped before suspending"),
                };
                s.slots.set(
                    slot,
                    Slot::Suspended {
                        part,
                        remaining,
                        total,
                        holds,
                    },
                );
                s.slot_generation[slot] += 1; // cancel the scheduled ProcessDone
            }
        }
    }

    /// Continues every paused part (after a repair, or at a shift's start).
    fn resume_slots(&mut self, server: usize) {
        self.mark_server(server);
        for slot in 0..self.servers[server].slots.len() {
            if let Slot::Suspended {
                part,
                remaining,
                total,
                holds,
            } = self.servers[server].slots[slot]
            {
                let finish = self.now + remaining;
                self.servers[server].slots.set(
                    slot,
                    Slot::Busy {
                        part,
                        finish,
                        total,
                        holds,
                    },
                );
                self.schedule_process_done(server, slot, finish);
            }
        }
    }

    /// A conveyor the source was waiting for has room: held parts get on in
    /// order, and the next interarrival time starts when the last is on.
    fn release_held(&mut self, source: usize) {
        if self.sources[source].held.is_empty() {
            return; // already left by another conveyor (`first_available`)
        }
        let spec = &self.spec.sources[source];
        let outputs = &spec.outputs;
        while let Some(&(part, target)) = self.sources[source].held.front() {
            if !self.try_send(part, target, outputs, &spec.routing) {
                self.wait_for(target, outputs);
                return;
            }
            self.dirty.sources.mark(source);
            self.sources[source].held.pop_front();
        }
        self.schedule_arrival(source);
    }

    /// Puts a part on its target conveyor or, with no target, on the
    /// preferred output with room (see the module docs).
    fn try_send(
        &mut self,
        part: Part,
        target: Target,
        outputs: &[usize],
        routing: &Routing,
    ) -> bool {
        match target {
            Some(conveyor) => self.try_enter(conveyor, part),
            None => {
                // The routes open to this part (all, but for `when` conditions)
                // that have room.
                let (routes, shortest, line) = match routing {
                    Routing::Among {
                        routes,
                        shortest,
                        line,
                    } => (Some(routes), *shortest, *line),
                    Routing::ShortestQueue => (None, true, false),
                    _ => (None, false, false),
                };
                if routes.is_some_and(|r| r.iter().any(|(w, _)| w.is_some())) {
                    self.refresh_readings();
                }
                let now = self.now;
                // Validated: these conditions draw nothing (they're checked again on each try).
                let mut no_draws = Rng::from_seed(0);
                let open: Vec<usize> = match routes {
                    Some(routes) => routes
                        .iter()
                        .filter(|(when, _)| {
                            when.as_ref().is_none_or(|w| {
                                w.eval(
                                    &part.attributes,
                                    part.entity,
                                    now,
                                    &self.variables,
                                    &mut no_draws,
                                ) != 0.0
                            })
                        })
                        .map(|&(_, c)| c)
                        .collect(),
                    None => outputs.to_vec(),
                }
                .into_iter()
                .filter(|&c| self.conveyors[c].can_enter(&self.spec.conveyors[c], now))
                .collect();
                // Skip a route to a server that's closed (off shift, or no
                // capacity at this time of day) or down, while another leads
                // to one that works; if none does, any route will do, and
                // the part waits there.
                let works = |c: usize| match self.spec.conveyors[c].to {
                    Node::Server(s) => self.servers[s].is_up() && self.servers[s].open > 0,
                    _ => true,
                };
                let working: Vec<usize> = open.iter().copied().filter(|&c| works(c)).collect();
                let candidates = if working.is_empty() { open } else { working };
                let count = |c: usize| {
                    let behind = match (line, self.spec.conveyors[c].to) {
                        (true, Node::Server(s)) => self.servers[s].parts.current() as usize,
                        _ => 0,
                    };
                    self.conveyors[c].belt.len() + behind
                };
                // `min_by_key` keeps the first of equal keys: ties go to the route listed first.
                let chosen = if shortest {
                    candidates.iter().copied().min_by_key(|&c| count(c))
                } else {
                    candidates.first().copied()
                };
                chosen.is_some_and(|c| self.try_enter(c, part))
            }
        }
    }

    fn wait_for(&mut self, target: Target, outputs: &[usize]) {
        match target {
            Some(conveyor) => self.wait_for_room(conveyor),
            None => {
                for &c in outputs {
                    self.wait_for_room(c);
                }
            }
        }
    }

    // --- Conveyors ---

    fn try_enter(&mut self, conveyor: usize, mut part: Part) -> bool {
        self.mark_conveyor(conveyor);
        let c = &self.spec.conveyors[conveyor];
        if !self.conveyors[conveyor].can_enter(c, self.now) {
            return false;
        }
        let left = (!self.rerouting).then(|| place(c.from));
        self.passed(&mut part, left, Some(Place::Conveyor(conveyor)));
        let state = &mut self.conveyors[conveyor];
        if c.transport_by().is_some() {
            // Waits where it is for a vehicle.
            state.pickup.push_back((part, self.now, false));
            state.entered += 1;
            self.observer.record(
                self.now,
                TraceEvent::EnteredConveyor {
                    part: part.id,
                    conveyor,
                },
            );
            self.call_vehicle(conveyor);
            return true;
        }
        // Where it goes in line: at the back, unless a queue's order puts it ahead.
        let belt = &state.belt;
        let (now, variables) = (self.now, &self.variables);
        let ahead_of = |behind: &dyn Fn(&Part) -> bool| belt.iter().position(|p| behind(&p.part));
        let key = |p: &Part| {
            c.order
                .key(&p.attributes, p.entity, now, variables)
                .unwrap_or(0.0)
        };
        let at = match &c.order {
            QueueOrder::FirstIn => None,
            QueueOrder::LastIn => Some(0),
            QueueOrder::ByType(rank) => ahead_of(&|p| rank[p.entity] > rank[part.entity]),
            order => {
                let mine = key(&part);
                if order.lowest_first() {
                    ahead_of(&|p| key(p) > mine)
                } else {
                    ahead_of(&|p| key(p) < mine)
                }
            }
        }
        .unwrap_or(belt.len());
        // Never ahead of the parts a signal or a match already let go.
        let at = match state.gate {
            Gate::Signal { released } | Gate::Match { released } => at.max(released),
            Gate::Open | Gate::Condition { .. } | Gate::Live => at,
        };
        state.belt.insert(
            at,
            OnBelt {
                part,
                pos: 0.0,
                since: self.now,
                entered: self.now,
                fleet: 0,
            },
        );
        state.entered += 1;
        self.observer.record(
            self.now,
            TraceEvent::EnteredConveyor {
                part: part.id,
                conveyor,
            },
        );
        // A new front part reaches the end (of a queue: at once).
        if at == 0 {
            self.schedule_reach_end(conveyor);
            if c.preempts.is_some() {
                self.preempt(conveyor);
            }
        } else if let Node::Server(server) = c.to
            && let ServerKind::Assembly { by_group: true, .. } = self.spec.servers[server].kind
            && self.servers[server].kit_group.is_none()
        {
            // A group kit looks at every part waiting: this one may complete one.
            self.request_pull(server);
        }
        if let Some(patience) = &c.patience {
            self.refresh_readings();
            let state = &mut self.conveyors[conveyor];
            let wait = duration(time_for(
                patience.get(part.entity),
                &part,
                self.now,
                &self.variables,
                &mut state.patience_rng,
                &mut state.not_times,
            ));
            self.events.schedule(
                self.now + wait,
                Event::GiveUp {
                    conveyor,
                    part: part.id,
                },
            );
        }
        if let Some(Hold::Match(m)) = c.hold {
            self.try_match(m);
        }
        true
    }

    /// A match lets go a part from each of its queues, as many times as each
    /// has one waiting (with the same value of its attribute, when it has
    /// one), and the queues' fronts move on.
    fn try_match(&mut self, m: usize) {
        let spec = self.spec;
        let group = &spec.matches[m];
        let mut matched = false;
        loop {
            let unreleased = |sim: &Self, q: usize| {
                let state = &sim.conveyors[q];
                let Gate::Match { released } = state.gate else {
                    unreachable!("a matched queue has a match gate");
                };
                (released, state.belt.len())
            };
            match group.by {
                None => {
                    if !group.queues.iter().all(|&q| {
                        let (released, waiting) = unreleased(self, q);
                        waiting > released
                    }) {
                        break;
                    }
                }
                Some(attribute) => {
                    // The first value, in the first queue's order, that every
                    // queue has waiting; each queue's first part with it moves
                    // up to just behind the parts already let go.
                    let first = group.queues[0];
                    let (released, _) = unreleased(self, first);
                    let value = self.conveyors[first]
                        .belt
                        .iter()
                        .skip(released)
                        .map(|p| p.part.attributes[attribute])
                        .find(|v| {
                            group.queues[1..].iter().all(|&q| {
                                let (r, _) = unreleased(self, q);
                                self.conveyors[q]
                                    .belt
                                    .iter()
                                    .skip(r)
                                    .any(|p| p.part.attributes[attribute] == *v)
                            })
                        });
                    let Some(value) = value else {
                        break;
                    };
                    for &q in &group.queues {
                        let (r, _) = unreleased(self, q);
                        let belt = &mut self.conveyors[q].belt;
                        let at = r + belt
                            .iter()
                            .skip(r)
                            .position(|p| p.part.attributes[attribute] == value)
                            .expect("checked");
                        if at != r {
                            let part = belt.remove(at).expect("found");
                            belt.insert(r, part);
                            if r == 0 {
                                // A new front part: when it gets to the end.
                                self.schedule_reach_end(q);
                            }
                        }
                    }
                }
            }
            for &q in &group.queues {
                self.mark_conveyor(q);
                if let Gate::Match { released } = &mut self.conveyors[q].gate {
                    *released += 1;
                }
            }
            matched = true;
        }
        if matched {
            for &q in &group.queues {
                self.kick(q);
            }
        }
    }

    /// A part's patience ran out: if it's still waiting in the queue, it
    /// leaves and is lost, and there's room for another.
    fn give_up(&mut self, conveyor: usize, part: PartId) {
        self.mark_conveyor(conveyor);
        let state = &mut self.conveyors[conveyor];
        let Some(at) = state.belt.iter().position(|p| p.part.id == part) else {
            return; // already taken
        };
        // A part taken out of service and put back has been served: it waits
        // for the rest and doesn't give up.
        if state.belt[at].part.left.is_some() {
            return;
        }
        let mut gone = state.belt.remove(at).expect("found").part;
        if let Some(released) = state.gate.released()
            && at < *released
        {
            *released -= 1;
        }
        state.gave_up += 1;
        state.gave_up_by_type[gone.entity] += 1;
        state.departed_total += 1;
        // It goes on by `on_give_up` if that has room; otherwise it's lost.
        let to = self.spec.conveyors[conveyor]
            .on_give_up
            .filter(|&g| self.conveyors[g].can_enter(&self.spec.conveyors[g], self.now));
        self.observer
            .record(self.now, TraceEvent::GaveUp { part, conveyor, to });
        match to {
            Some(g) => {
                self.rerouting = true;
                let entered = self.try_enter(g, gone);
                self.rerouting = false;
                debug_assert!(entered, "checked for room");
            }
            None => {
                self.totals.lost += 1;
                self.give_back(&mut gone, None);
                self.lose_riders(gone.id);
            }
        }
        if at == 0 {
            self.schedule_reach_end(conveyor);
        }
        for i in 0..self.restockers[conveyor].len() {
            self.review(self.restockers[conveyor][i]);
        }
        self.after_departure(conveyor);
    }

    fn schedule_reach_end(&mut self, conveyor: usize) {
        let c = &self.spec.conveyors[conveyor];
        let state = &mut self.conveyors[conveyor];
        state.generation += 1;
        state.head_arrived = None;
        let Some(head) = state.positions(c, self.now).next() else {
            return;
        };
        let at = after(self.now, c.length - head, c.speed);
        self.events.schedule(
            at,
            Event::ReachEnd {
                conveyor,
                generation: state.generation,
            },
        );
    }

    /// The head part reached the end: sinks take it at once; servers decide.
    fn head_at_end(&mut self, conveyor: usize) {
        if matches!(self.conveyors[conveyor].gate, Gate::Live) && !self.head_may_go(conveyor) {
            self.check_clock_gate_later(conveyor);
        }
        match self.spec.conveyors[conveyor].to {
            // Held: a signal or the condition opening calls back.
            Node::Sink(_) if !self.head_may_go(conveyor) => {}
            Node::Sink(sink) => {
                let part = self.take_head(conveyor);
                self.exit(sink, part);
                self.after_departure(conveyor);
            }
            Node::Server(server) => self.request_pull(server),
            Node::Source(_) => unreachable!("validated: conveyors don't end at sources"),
        }
    }

    /// Removes the head part, which must be at the end.
    fn take_head(&mut self, conveyor: usize) -> Part {
        self.mark_conveyor(conveyor);
        let c = &self.spec.conveyors[conveyor];
        debug_assert!(self.head_may_go(conveyor));
        // Everyone stopped behind the head starts moving again: record
        // real positions as the new free-movement baseline. Same arithmetic
        // as `positions`, done in place.
        let now = self.now;
        let state = &mut self.conveyors[conveyor];
        // Without a length, everyone is at the end already: nothing to move.
        if !no_length(c) {
            let positions: Vec<f64> = state.positions(c, now).collect();
            for (p, pos) in state.belt.iter_mut().zip(positions) {
                p.pos = pos;
                p.since = now;
            }
        }
        // A non-accumulating belt moves again.
        state.stopped_at = None;
        if let Some(released) = state.gate.released() {
            *released -= 1;
        }
        let mut head = state.belt.pop_front().expect("head exists");
        state.departed_total += 1;
        let time = (now - head.entered).as_secs_f64();
        // Traveling: the belt's length at its speed, or a vehicle's trip; the
        // rest of the time on it (stopped, queued) is waiting.
        let travel = match c.transport_by() {
            Some((_, distance)) => distance / self.spec.vehicles[head.fleet].speed,
            None if c.is_queue() => 0.0,
            None => (c.length / c.speed).min(time),
        };
        head.part.spent.travel += travel;
        // Time on a queue or a conveyor costs what it says, per part and
        // hour: a conveyor's split like its time, traveling and waiting.
        if let Some(rate) = self
            .spec
            .part_costs
            .as_ref()
            .and_then(|pc| pc.queues.get(conveyor))
        {
            let moving = if c.transport_by().is_some() {
                0.0
            } else {
                travel
            };
            head.part.spent.cost[TRAVEL] += rate * moving;
            head.part.spent.cost[WAITING] += rate * (time - moving);
            self.charged += rate * time;
        }
        // A part put back after being taken out of service: its second wait
        // apart, so the queue's wait stays the wait before service.
        if head.part.left.is_some() {
            state.requeued.add(time);
        } else {
            state.time.add(time);
            state.time_by_type[head.part.entity].add(time);
            // A transport counts its waits for pickup instead, as it loads them.
            if c.is_queue() {
                if let Some(times) = &mut state.times {
                    times.add(time);
                }
                if c.target_wait.is_some_and(|target| time <= target + 1e-9) {
                    state.within_target += 1;
                    state.within_target_by_type[head.part.entity] += 1;
                }
            }
        }
        self.schedule_reach_end(conveyor);
        // Restocking sources watching this queue check their stock.
        for i in 0..self.restockers[conveyor].len() {
            self.review(self.restockers[conveyor][i]);
        }
        // Out of the conveyor, into a server, or at a sink: its end.
        let next = place(c.to);
        self.passed(&mut head.part, Some(Place::Conveyor(conveyor)), None);
        match next {
            Place::Sink(_) => self.passed(&mut head.part, Some(next), None),
            _ => self.passed(&mut head.part, None, Some(next)),
        }
        head.part
    }

    /// A part left the conveyor: the object feeding it may now have room.
    fn after_departure(&mut self, conveyor: usize) {
        if self.conveyors[conveyor].upstream_waiting {
            self.wait_for_room(conveyor);
        }
    }

    /// The object feeding `conveyor` has a part that can't get on. Notify it
    /// now if there's room, or arrange to check again when there may be.
    fn wait_for_room(&mut self, conveyor: usize) {
        let c = &self.spec.conveyors[conveyor];
        let state = &mut self.conveyors[conveyor];
        state.upstream_waiting = true;
        if state.can_enter(c, self.now) {
            self.notify_upstream(conveyor);
            return;
        }
        if state.occupancy() >= c.capacity as usize {
            return; // the next departure calls back
        }
        // Room depends on the last part moving one spacing from the entrance.
        let last = *state.belt.back().expect("not empty, or we could enter");
        let real = state.positions(c, self.now).last().expect("not empty");
        let free = last.pos + c.speed * (self.now - last.since).as_secs_f64();
        if real >= free - EPS {
            // Moving: check when it should be one spacing in. It may get
            // stopped before that; the check then waits for a departure.
            let at = after(self.now, c.spacing - real, c.speed);
            self.events.schedule(at, Event::EntryCheck { conveyor });
        }
        // Otherwise it's stopped behind a queue; the next departure calls back.
    }

    fn entry_check(&mut self, conveyor: usize) {
        if self.conveyors[conveyor].upstream_waiting {
            self.wait_for_room(conveyor);
        }
    }

    fn notify_upstream(&mut self, conveyor: usize) {
        self.conveyors[conveyor].upstream_waiting = false;
        match self.spec.conveyors[conveyor].from {
            Node::Source(source) => self.release_held(source),
            Node::Server(server) => self.release_blocked(server),
            Node::Sink(_) => unreachable!("validated: conveyors don't start at sinks"),
        }
    }

    // --- Paced lines ---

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
    fn takt_up(&mut self, line: usize) {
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
    fn station_done(&mut self, server: usize) {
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

    // --- Vehicles ---

    /// How far apart two objects are for a vehicle: along a transport
    /// between them (either way), or `fallback` if there's none.
    fn distance(&self, a: Node, b: Node, fallback: f64) -> f64 {
        if a == b {
            return 0.0;
        }
        self.spec
            .conveyors
            .iter()
            .find_map(|c| {
                let (_, d) = c.transport_by()?;
                ((c.from == a && c.to == b) || (c.from == b && c.to == a)).then_some(d)
            })
            .unwrap_or(fallback)
    }

    /// Calls a vehicle for a part that just came to a transport. With several
    /// fleets, one waiting there to fill up takes it, or else the vehicle
    /// that gets there first; the fleet listed first on a tie. With none
    /// free, the part waits for whichever fleet comes back first.
    fn call_vehicle(&mut self, conveyor: usize) {
        let spec = self.spec;
        let c = &spec.conveyors[conveyor];
        let (fleets, distance) = c.transport_by().expect("a transport");
        if let &[only] = fleets {
            return self.dispatch(only);
        }
        let mut first: Option<(f64, usize)> = None;
        for &fleet in fleets {
            let fs = &self.fleets[fleet];
            if fs.off_shift || !self.in_hand(fleet, self.now) {
                continue;
            }
            let filling = fs.vehicles.iter().any(|v| {
                v.phase == Phase::Waiting && v.job.as_ref().is_some_and(|j| j.conveyor == conveyor)
            });
            let on_break = fs.vehicles.iter().filter(|v| v.busy()).count() >= fs.on_duty;
            let away = if filling {
                Some(-1.0)
            } else if on_break {
                None
            } else {
                fs.vehicles
                    .iter()
                    .filter(|v| v.phase == Phase::Idle)
                    .map(|v| {
                        self.distance(v.at, c.from, distance) / spec.vehicles[fleet].empty_speed
                    })
                    .min_by(f64::total_cmp)
            };
            if let Some(away) = away
                && first.is_none_or(|(best, _)| away < best)
            {
                first = Some((away, fleet));
            }
        }
        if let Some((_, fleet)) = first {
            self.dispatch(fleet);
        }
    }

    /// Sends idle vehicles to the parts that have waited longest, each to
    /// the nearest idle vehicle, which claims as many more waiting at the
    /// same transport as it carries. Vehicles waiting for more parts get
    /// them first.
    fn dispatch(&mut self, fleet: usize) {
        let spec = self.spec;
        if self.fleets[fleet].off_shift {
            return;
        }
        for vehicle in 0..self.fleets[fleet].vehicles.len() {
            if self.fleets[fleet].vehicles[vehicle].phase == Phase::Waiting
                && self.claim(fleet, vehicle) > 0
            {
                self.load_next(fleet, vehicle);
            }
        }
        // Parts no vehicle is coming for yet, oldest first.
        let mut pending: Vec<(SimTime, usize, usize)> = Vec::new();
        for (i, c) in spec.conveyors.iter().enumerate() {
            if c.transport_by().is_some_and(|(f, _)| f.contains(&fleet)) {
                for (k, &(_, since, assigned)) in self.conveyors[i].pickup.iter().enumerate() {
                    if !assigned && self.in_hand(fleet, since) {
                        pending.push((since, i, k));
                    }
                }
            }
        }
        pending.sort_by_key(|&(since, i, k)| (since, i, k));
        for (_, conveyor, k) in pending {
            if self.conveyors[conveyor].pickup[k].2 {
                continue; // claimed along with an older part
            }
            let c = &spec.conveyors[conveyor];
            let (_, distance) = c.transport_by().expect("a transport");
            let nearest = self.fleets[fleet]
                .vehicles
                .iter()
                .enumerate()
                .filter(|(_, v)| v.phase == Phase::Idle)
                .map(|(i, v)| (i, self.distance(v.at, c.from, distance)))
                .min_by(|a, b| a.1.total_cmp(&b.1));
            let Some((vehicle, empty)) = nearest else {
                return; // all busy: the next one free comes back here
            };
            // The rest are on break.
            let f = &self.fleets[fleet];
            if f.vehicles.iter().filter(|v| v.busy()).count() >= f.on_duty {
                return;
            }
            let speed = spec.vehicles[fleet].empty_speed;
            let until = self.now + duration(empty / speed);
            let v = &mut self.fleets[fleet].vehicles[vehicle];
            let from = v.at;
            v.phase = Phase::ToPickup;
            self.dirty.fleets.mark(fleet);
            v.at = c.from;
            v.job = Some(Job {
                conveyor,
                started: self.now,
                parts: Vec::new(),
                loaded: 0,
                unloaded: 0,
                wait_until: None,
            });
            self.claim(fleet, vehicle);
            self.observer.record(
                self.now,
                TraceEvent::VehicleTrip {
                    fleet,
                    vehicle,
                    from,
                    to: c.from,
                    until,
                    part: None,
                },
            );
            self.events
                .schedule(until, Event::Vehicle { fleet, vehicle });
            self.update_vehicle_clocks(fleet, vehicle);
        }
    }

    /// Whether a part waiting since then is for the fleet to carry now: any
    /// part on shift; after a shift with `finish_work`, those that were
    /// already waiting when it ended.
    fn in_hand(&self, fleet: usize, since: SimTime) -> bool {
        self.fleets[fleet].closing.is_none_or(|end| since <= end)
    }

    /// Claims parts waiting at the vehicle's transport, oldest first, while
    /// it has room; returns how many.
    fn claim(&mut self, fleet: usize, vehicle: usize) -> usize {
        let carries = self.spec.vehicles[fleet].carries as usize;
        let closing = self.fleets[fleet].closing;
        let job = self.fleets[fleet].vehicles[vehicle]
            .job
            .as_mut()
            .expect("a vehicle claiming parts has a job");
        let conveyor = job.conveyor;
        let mut claimed = 0;
        for (part, since, assigned) in self.conveyors[conveyor].pickup.iter_mut() {
            if job.parts.len() >= carries {
                break;
            }
            if !*assigned && closing.is_none_or(|end| *since <= end) {
                *assigned = true;
                job.parts.push((*part, *since));
                claimed += 1;
            }
        }
        // Another fleet finishing its shift's work may have waited for these.
        let (fleets, _) = self.spec.conveyors[conveyor]
            .transport_by()
            .expect("a transport");
        if claimed > 0 {
            for &other in fleets.iter().filter(|&&f| f != fleet) {
                self.close_fleet(other);
            }
        }
        claimed
    }

    /// Loads the next part it claimed: the part leaves where it waited.
    fn load_next(&mut self, fleet: usize, vehicle: usize) {
        let job = self.fleets[fleet].vehicles[vehicle]
            .job
            .as_ref()
            .expect("a loading vehicle has a job");
        let (conveyor, (part, since)) = (job.conveyor, job.parts[job.loaded]);
        self.mark_conveyor(conveyor);
        let state = &mut self.conveyors[conveyor];
        let k = state
            .pickup
            .iter()
            .position(|(p, _, _)| p.id == part.id)
            .expect("the part waits for this vehicle");
        state.pickup.remove(k);
        state.in_transit += 1;
        let wait = (self.now - since).as_secs_f64();
        state.pickup_wait.add(wait);
        if let Some(times) = &mut state.times {
            times.add(wait);
        }
        if self.spec.conveyors[conveyor]
            .target_wait
            .is_some_and(|target| wait <= target + 1e-9)
        {
            state.within_target += 1;
        }
        self.observer.record(
            self.now,
            TraceEvent::Loaded {
                part: part.id,
                fleet,
                vehicle,
            },
        );
        let load = duration(
            self.fleets[fleet]
                .handling_rng
                .sample(&self.spec.vehicles[fleet].load_time),
        );
        self.fleets[fleet].vehicles[vehicle].phase = Phase::Loading;
        self.dirty.fleets.mark(fleet);
        self.events
            .schedule(self.now + load, Event::Vehicle { fleet, vehicle });
    }

    /// Sets off with what it loaded.
    fn depart(&mut self, fleet: usize, vehicle: usize) {
        let spec = self.spec;
        let v = &mut self.fleets[fleet].vehicles[vehicle];
        v.wait_generation += 1;
        let job = v.job.as_ref().expect("a departing vehicle has a job");
        let c = &spec.conveyors[job.conveyor];
        let (_, distance) = c.transport_by().expect("a transport");
        let first = job.parts[0].0.id;
        let until = self.now + duration(distance / spec.vehicles[fleet].speed);
        // The trip's cost so far and the drive, shared by the parts on board.
        if let Some(pc) = &spec.part_costs {
            let job = v.job.as_mut().expect("a departing vehicle has a job");
            let share =
                pc.vehicles[fleet] * (until - job.started).as_secs_f64() / job.parts.len() as f64;
            for (part, _) in &mut job.parts {
                part.spent.cost[TRAVEL] += share;
            }
            self.charged += share * job.parts.len() as f64;
        }
        v.phase = Phase::Carrying;
        self.dirty.fleets.mark(fleet);
        v.at = c.to;
        self.observer.record(
            self.now,
            TraceEvent::VehicleTrip {
                fleet,
                vehicle,
                from: c.from,
                to: c.to,
                until,
                part: Some(first),
            },
        );
        self.events
            .schedule(until, Event::Vehicle { fleet, vehicle });
    }

    /// A vehicle finished a step: arrived to pick up, loaded a part, arrived
    /// to deliver, or unloaded a part.
    fn vehicle_step(&mut self, fleet: usize, vehicle: usize) {
        let f = &self.spec.vehicles[fleet];
        match self.fleets[fleet].vehicles[vehicle].phase {
            Phase::ToPickup => {
                // More may have come while it drove there.
                self.claim(fleet, vehicle);
                self.load_next(fleet, vehicle);
            }
            Phase::Loading => {
                let job = self.fleets[fleet].vehicles[vehicle]
                    .job
                    .as_mut()
                    .expect("a loading vehicle has a job");
                job.loaded += 1;
                let more = job.loaded < job.parts.len();
                if more || self.claim(fleet, vehicle) > 0 {
                    return self.load_next(fleet, vehicle);
                }
                // Loaded what was there: leave when full, or wait for more
                // (at most `waits` from now) while on shift.
                let job = self.fleets[fleet].vehicles[vehicle]
                    .job
                    .as_mut()
                    .expect("a loading vehicle has a job");
                let full = job.parts.len() >= f.carries as usize;
                let until = *job.wait_until.get_or_insert(self.now + f.waits);
                let working = !self.fleets[fleet].off_shift && self.fleets[fleet].closing.is_none();
                if full || self.now >= until || !working {
                    self.depart(fleet, vehicle);
                } else {
                    let v = &mut self.fleets[fleet].vehicles[vehicle];
                    v.phase = Phase::Waiting;
                    self.dirty.fleets.mark(fleet);
                    v.wait_generation += 1;
                    let generation = v.wait_generation;
                    self.events.schedule(
                        until,
                        Event::VehicleWait {
                            fleet,
                            vehicle,
                            generation,
                        },
                    );
                }
            }
            Phase::Carrying => self.unload_next(fleet, vehicle),
            Phase::Parking => {
                // Parked: free for the next job, or it fails now if a failure came on the way.
                let v = &mut self.fleets[fleet].vehicles[vehicle];
                v.phase = Phase::Idle;
                self.dirty.fleets.mark(fleet);
                if let Some(mode) = v.due.take() {
                    self.fail_vehicle(fleet, vehicle, mode);
                } else {
                    self.update_vehicle_clocks(fleet, vehicle);
                    self.dispatch(fleet);
                }
                self.close_fleet(fleet);
            }
            Phase::Unloading => {
                // Delivered: at the transport's end, for the next object.
                let job = self.fleets[fleet].vehicles[vehicle]
                    .job
                    .as_mut()
                    .expect("an unloading vehicle has a job");
                let conveyor = job.conveyor;
                let (part, since) = job.parts[job.unloaded];
                job.unloaded += 1;
                let more = job.unloaded < job.parts.len();
                self.mark_conveyor(conveyor);
                let state = &mut self.conveyors[conveyor];
                state.in_transit -= 1;
                state.belt.push_back(OnBelt {
                    part,
                    pos: 0.0,
                    since: self.now,
                    entered: since,
                    fleet,
                });
                self.observer.record(
                    self.now,
                    TraceEvent::Delivered {
                        part: part.id,
                        conveyor,
                    },
                );
                if self.conveyors[conveyor].belt.len() == 1 {
                    self.schedule_reach_end(conveyor);
                }
                self.fleets[fleet].delivered += 1;
                if more {
                    self.unload_next(fleet, vehicle);
                } else {
                    self.finish_job(fleet, vehicle);
                }
            }
            Phase::Idle | Phase::Waiting | Phase::Down => {
                unreachable!("no pending step while idle, waiting or down")
            }
        }
    }

    fn unload_next(&mut self, fleet: usize, vehicle: usize) {
        let unload = duration(
            self.fleets[fleet]
                .handling_rng
                .sample(&self.spec.vehicles[fleet].unload_time),
        );
        // Unloading a part is that part's cost.
        if let Some(pc) = &self.spec.part_costs {
            let cost = pc.vehicles[fleet] * unload.as_secs_f64();
            let job = self.fleets[fleet].vehicles[vehicle]
                .job
                .as_mut()
                .expect("an unloading vehicle has a job");
            job.parts[job.unloaded].0.spent.cost[TRAVEL] += cost;
            self.charged += cost;
        }
        self.fleets[fleet].vehicles[vehicle].phase = Phase::Unloading;
        self.dirty.fleets.mark(fleet);
        self.events
            .schedule(self.now + unload, Event::Vehicle { fleet, vehicle });
    }

    /// Everything delivered: the vehicle is free, or fails if a failure came
    /// during the trip.
    fn finish_job(&mut self, fleet: usize, vehicle: usize) {
        let fs = &mut self.fleets[fleet];
        fs.trips += 1;
        let v = &mut fs.vehicles[vehicle];
        let from = v.job.take().map(|j| j.conveyor);
        v.phase = Phase::Idle;
        self.dirty.fleets.mark(fleet);
        if let Some(mode) = v.due.take() {
            self.fail_vehicle(fleet, vehicle, mode);
        } else {
            self.update_vehicle_clocks(fleet, vehicle);
        }
        self.dispatch(fleet);
        self.park(fleet, vehicle, from);
        self.close_fleet(fleet);
    }

    /// An idle vehicle with nothing to fetch drives to the nearest of its
    /// fleet's `park_at` places, unless it's at one. Distances come from the
    /// transports between two places; with none, the trip it just made
    /// (`last`), as for a pickup.
    fn park(&mut self, fleet: usize, vehicle: usize, last: Option<usize>) {
        let spec = self.spec;
        let f = &spec.vehicles[fleet];
        let v = &self.fleets[fleet].vehicles[vehicle];
        if f.park_at.is_empty() || v.phase != Phase::Idle || f.park_at.contains(&v.at) {
            return;
        }
        let fallback = last
            .and_then(|c| spec.conveyors[c].transport_by())
            .map_or(0.0, |(_, d)| d);
        let at = v.at;
        let (to, meters) = f
            .park_at
            .iter()
            .map(|&p| (p, self.distance(at, p, fallback)))
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .expect("park_at isn't empty");
        let until = self.now + duration(meters / f.empty_speed);
        let v = &mut self.fleets[fleet].vehicles[vehicle];
        v.phase = Phase::Parking;
        self.dirty.fleets.mark(fleet);
        v.at = to;
        self.observer.record(
            self.now,
            TraceEvent::VehicleTrip {
                fleet,
                vehicle,
                from: at,
                to,
                until,
                part: None,
            },
        );
        self.events
            .schedule(until, Event::Vehicle { fleet, vehicle });
        self.update_vehicle_clocks(fleet, vehicle);
    }

    /// After a shift with `finish_work`, the fleet stops once it has carried
    /// the parts that waited for it when the shift ended, and no vehicle is
    /// on a trip.
    fn close_fleet(&mut self, fleet: usize) {
        let Some(end) = self.fleets[fleet].closing else {
            return;
        };
        if self.fleets[fleet].vehicles.iter().any(|v| v.busy()) {
            return;
        }
        let waiting = self.spec.conveyors.iter().enumerate().any(|(i, c)| {
            c.transport_by().is_some_and(|(f, _)| f.contains(&fleet))
                && self.conveyors[i]
                    .pickup
                    .iter()
                    // One claimed is another fleet's: this one has no vehicle out.
                    .any(|&(_, since, claimed)| !claimed && since <= end)
        });
        if waiting {
            return;
        }
        let fs = &mut self.fleets[fleet];
        fs.closing = None;
        fs.off_shift = true;
        self.dirty.fleets.mark(fleet);
        for vehicle in 0..self.fleets[fleet].vehicles.len() {
            self.update_vehicle_clocks(fleet, vehicle);
        }
    }

    /// Runs or pauses a vehicle's failure clocks: they run while it's up and
    /// on shift (and on a trip, for `busy_time`), and pause while a failure
    /// is due.
    fn update_vehicle_clocks(&mut self, fleet: usize, vehicle: usize) {
        let working = !self.fleets[fleet].off_shift;
        let v = &mut self.fleets[fleet].vehicles[vehicle];
        let busy = v.busy();
        let up = v.phase != Phase::Down && v.due.is_none();
        for (mode, f) in self.spec.vehicles[fleet].failures.iter().enumerate() {
            let should_run = up
                && working
                && match f.clock {
                    FailureClock::ClockTime => true,
                    FailureClock::BusyTime => busy,
                    FailureClock::Parts => unreachable!("validated: vehicles count time"),
                };
            let state = &mut v.failures[mode];
            match (state.running_since, should_run) {
                (Some(since), false) => {
                    state.remaining = state.remaining - (self.now - since);
                    state.running_since = None;
                    state.generation += 1;
                }
                (None, true) => {
                    state.running_since = Some(self.now);
                    state.generation += 1;
                    self.events.schedule(
                        self.now + state.remaining,
                        Event::VehicleFailure {
                            fleet,
                            vehicle,
                            mode,
                            generation: state.generation,
                        },
                    );
                }
                _ => {}
            }
        }
    }

    /// A vehicle's uptime ran out: it fails now if it's free, or once it has
    /// delivered what it's on its way to fetch or carrying.
    fn vehicle_failure_due(&mut self, fleet: usize, vehicle: usize, mode: usize) {
        let v = &mut self.fleets[fleet].vehicles[vehicle];
        let state = &mut v.failures[mode];
        state.remaining = SimTime::ZERO;
        state.running_since = None;
        state.generation += 1;
        if v.phase == Phase::Idle {
            self.fail_vehicle(fleet, vehicle, mode);
        } else {
            v.due = Some(mode);
            self.update_vehicle_clocks(fleet, vehicle);
        }
    }

    fn fail_vehicle(&mut self, fleet: usize, vehicle: usize, mode: usize) {
        let fs = &mut self.fleets[fleet];
        fs.failure_count += 1;
        let v = &mut fs.vehicles[vehicle];
        v.phase = Phase::Down;
        self.dirty.fleets.mark(fleet);
        let downtime = v.failures[mode]
            .downtime_rng
            .sample(&self.spec.vehicles[fleet].failures[mode].downtime);
        self.events.schedule(
            self.now + duration(downtime),
            Event::VehicleRepair {
                fleet,
                vehicle,
                mode,
            },
        );
        self.observer.record(
            self.now,
            TraceEvent::VehicleFailed {
                fleet,
                vehicle,
                failure: mode,
            },
        );
        self.update_vehicle_clocks(fleet, vehicle);
    }

    fn repair_vehicle(&mut self, fleet: usize, vehicle: usize, mode: usize) {
        let v = &mut self.fleets[fleet].vehicles[vehicle];
        v.phase = Phase::Idle;
        self.dirty.fleets.mark(fleet);
        let state = &mut v.failures[mode];
        (state.remaining, _) = draw_uptime(
            &mut state.uptime_rng,
            &self.spec.vehicles[fleet].failures[mode].uptime,
        );
        self.observer.record(
            self.now,
            TraceEvent::VehicleRepaired {
                fleet,
                vehicle,
                failure: mode,
            },
        );
        self.update_vehicle_clocks(fleet, vehicle);
        self.dispatch(fleet);
        self.park(fleet, vehicle, None);
        self.close_fleet(fleet);
    }

    // --- Preemption ---

    /// Whether `a` goes before `b` by a queue's order (strictly).
    fn ahead(order: &QueueOrder, a: &Part, b: &Part, now: SimTime, variables: &[f64]) -> bool {
        match order {
            QueueOrder::ByType(rank) => rank[a.entity] < rank[b.entity],
            QueueOrder::FirstIn | QueueOrder::LastIn => false,
            _ => {
                let key = |p: &Part| {
                    order
                        .key(&p.attributes, p.entity, now, variables)
                        .unwrap_or(0.0)
                };
                if order.lowest_first() {
                    key(a) < key(b)
                } else {
                    key(a) > key(b)
                }
            }
        }
    }

    /// The front part of a preempting queue: if its server has no free slot
    /// and is working on a part it goes before, that part (the last by the
    /// order, the latest started of equals) goes back in line, and the server
    /// takes the front part when it gets to the end.
    fn preempt(&mut self, conveyor: usize) {
        let spec = self.spec;
        let c = &spec.conveyors[conveyor];
        let (Node::Server(server), Some(how)) = (c.to, c.preempts) else {
            return;
        };
        let front = self.conveyors[conveyor].belt[0].part;
        let s = &self.servers[server];
        if !s.is_up() || s.free_slots() > 0 {
            return;
        }
        let victim = s
            .slots
            .iter()
            .enumerate()
            .filter_map(|(k, slot)| match slot {
                Slot::Busy {
                    part,
                    finish,
                    total,
                    ..
                } => Some((k, *part, *finish - *total)),
                _ => None,
            })
            .filter(|(_, part, _)| Self::ahead(&c.order, &front, part, self.now, &self.variables))
            // The furthest back by the order; of equals, the latest started.
            .max_by(|a, b| {
                if Self::ahead(&c.order, &b.1, &a.1, self.now, &self.variables) {
                    std::cmp::Ordering::Greater
                } else if Self::ahead(&c.order, &a.1, &b.1, self.now, &self.variables) {
                    std::cmp::Ordering::Less
                } else {
                    a.2.cmp(&b.2)
                }
            });
        let Some((slot, mut part, started)) = victim else {
            return;
        };
        self.mark_server(server);
        let Slot::Busy {
            finish,
            total,
            holds,
            ..
        } = self.servers[server].slots[slot]
        else {
            unreachable!("picked a busy slot");
        };
        // What it did counts as processing; what's left (or all of it) it does later.
        let done = (self.now - started).max(SimTime::ZERO).min(total);
        if spec.servers[server].value_added {
            part.spent.value_added += done.as_secs_f64();
        } else {
            part.spent.other_processing += done.as_secs_f64();
        }
        if let Some(pc) = &spec.part_costs {
            let units: f64 = spec.servers[server]
                .needs
                .iter()
                .map(|&(r, n)| f64::from(n) * pc.resources[r])
                .sum();
            let cost = (pc.servers[server] + units) * done.as_secs_f64();
            part.spent.cost[if spec.servers[server].value_added {
                VALUE_ADDED
            } else {
                OTHER_PROCESSING
            }] += cost;
            self.charged += cost;
        }
        part.left = Some(match how {
            OnFailure::Resume => (finish - self.now).min(total),
            OnFailure::Restart => total,
            OnFailure::Scrap => unreachable!("validated: `on_preempt` doesn't scrap"),
        });
        if holds {
            for (r, unit) in self.take_walkers(server, slot) {
                self.resources[r].units[unit].free = true;
            }
            for &(r, units) in &spec.servers[server].needs {
                self.dirty.resources.mark(r);
                self.resources[r].in_use -= units;
            }
        }
        let st = &mut self.servers[server];
        st.slots.set(slot, Slot::Idle);
        st.slot_generation[slot] += 1; // cancel its ProcessDone
        st.preempted += 1;
        // Back in line, by the order (behind the part that took its place).
        self.mark_conveyor(conveyor);
        let (now, variables) = (self.now, &self.variables);
        let state = &mut self.conveyors[conveyor];
        let at = state
            .belt
            .iter()
            .position(|p| Self::ahead(&c.order, &part, &p.part, now, variables))
            .unwrap_or(state.belt.len());
        state.belt.insert(
            at,
            OnBelt {
                part,
                pos: 0.0,
                since: self.now,
                entered: self.now,
                fleet: 0,
            },
        );
        self.observer.record(
            self.now,
            TraceEvent::Preempted {
                part: part.id,
                server,
                conveyor,
            },
        );
        self.update_failure_clocks(server);
        if holds && !spec.servers[server].needs.is_empty() {
            self.serve_resource_queue();
        }
    }

    // --- Walking units ---

    /// Sends the units `server` needs of resources that walk, for the part in
    /// `slot`: the nearest free ones (on duty first). Returns how long until
    /// the last gets there.
    fn walk_to(&mut self, server: usize, slot: usize) -> SimTime {
        let spec = self.spec;
        let mut longest = SimTime::ZERO;
        for &(r, n) in &spec.servers[server].needs {
            let Some(w) = &spec.resources[r].walks else {
                continue;
            };
            self.dirty.resources.mark(r);
            for _ in 0..n {
                let res = &mut self.resources[r];
                let on_duty = res.capacity as usize;
                let nearest = |duty_only: bool| {
                    res.units
                        .iter()
                        .enumerate()
                        .filter(|(i, u)| u.free && (!duty_only || *i < on_duty))
                        .min_by(|a, b| {
                            w.distances[a.1.at][server].total_cmp(&w.distances[b.1.at][server])
                        })
                        .map(|(i, _)| i)
                };
                let Some(i) = nearest(true).or_else(|| nearest(false)) else {
                    break;
                };
                let unit = &mut res.units[i];
                let meters = w.distances[unit.at][server];
                let time = duration(meters / w.speed);
                unit.free = false;
                unit.at = server;
                unit.until = self.now + time;
                res.walked += meters;
                longest = longest.max(time);
                let slots = &mut self.walkers[server];
                if slots.len() <= slot {
                    slots.resize_with(slot + 1, Vec::new);
                }
                slots[slot].push((r, i));
            }
        }
        if longest > SimTime::ZERO {
            self.events
                .schedule(self.now + longest, Event::Walked { server });
        }
        longest
    }

    /// The walking units a slot held, no longer its own.
    fn take_walkers(&mut self, server: usize, slot: usize) -> Vec<(usize, usize)> {
        self.walkers[server]
            .get_mut(slot)
            .map(std::mem::take)
            .unwrap_or_default()
    }

    // --- Servers ---

    /// The server may be able to take a part. With one input it takes it
    /// now; with several, a `Pull` event decides after everything due now.
    fn request_pull(&mut self, server: usize) {
        if self.spec.servers[server].inputs.len() == 1 {
            self.pull(server);
        } else if !self.servers[server].pull_pending {
            self.servers[server].pull_pending = true;
            self.events.schedule(self.now, Event::Pull { server });
        }
    }

    /// Takes waiting parts into free slots, choosing inputs by the server's rule.
    fn pull(&mut self, server: usize) {
        self.mark_server(server);
        self.servers[server].pull_pending = false;
        if self.servers[server].stop_due() {
            return; // the stop comes first; repair pulls again
        }
        if self.spec.servers[server].kind != ServerKind::Single {
            return self.pull_collecting(server);
        }
        loop {
            let s = &self.servers[server];
            if !s.is_up() || s.free_slots() == 0 {
                return;
            }
            if !self.resources_available(server) {
                if self.any_input_waiting(server) && !self.servers[server].waiting_for_resources {
                    self.servers[server].waiting_for_resources = true;
                    self.resource_queue.push_back(server);
                }
                return;
            }
            let Some(conveyor) = self.choose_input(server, |_| true) else {
                return;
            };
            let part = self.take_head(conveyor);
            self.start_process(server, part, true);
            self.after_departure(conveyor);
        }
    }

    /// `assembles: group` (#321): the group to collect next, the complete
    /// one (every part its split made waiting in the inputs) that arrived
    /// first, its parts moved to the front of their queues. `None` if no
    /// group is complete.
    fn next_group(&mut self, server: usize) -> Option<(PartId, u32)> {
        let inputs = &self.spec.servers[server].inputs;
        // Group -> (size, parts waiting, arrival).
        let mut seen: std::collections::HashMap<PartId, (u32, u32, SimTime)> =
            std::collections::HashMap::new();
        for &c in inputs {
            for p in &self.conveyors[c].belt {
                let (key, size) = group_of(&p.part);
                seen.entry(key).or_insert((size, 0, p.part.created)).1 += 1;
            }
        }
        let (key, size) = seen
            .iter()
            .filter(|(_, (size, waiting, _))| waiting >= size)
            .min_by_key(|(key, (_, _, created))| (*created, **key))
            .map(|(key, (size, ..))| (*key, *size))?;
        for &c in inputs {
            let belt = &mut self.conveyors[c].belt;
            let mut front = 0;
            let mut new_head = false;
            for i in 0..belt.len() {
                if group_of(&belt[i].part).0 == key {
                    if i != front {
                        let part = belt.remove(i).expect("in range");
                        belt.insert(front, part);
                        new_head |= front == 0;
                    }
                    front += 1;
                }
            }
            if front > 0 {
                self.mark_conveyor(c);
            }
            if new_head {
                // A new front part: when it gets to the end.
                self.schedule_reach_end(c);
            }
        }
        Some((key, size))
    }

    /// A kit whose counts come from a formula works them out from its timed
    /// part, when that part is collected (#316).
    fn count_kit(&mut self, server: usize, part: &Part) {
        let ServerKind::Assembly {
            recipe,
            clock_of: Some(lead),
            ..
        } = &self.spec.servers[server].kind
        else {
            return;
        };
        if part.entity != *lead || recipe.iter().all(|(_, c)| c.fixed().is_some()) {
            return;
        }
        self.refresh_readings();
        let s = &mut self.servers[server];
        let counts = recipe
            .iter()
            .map(|(_, count)| match count {
                KitCount::Fixed(n) => *n,
                KitCount::Formula(e) => {
                    let v = e.eval(
                        &part.attributes,
                        part.entity,
                        self.now,
                        &self.variables,
                        &mut s.kit_rng,
                    );
                    if v.is_finite() && v > 0.0 {
                        v.round().min(u32::MAX as f64) as u32
                    } else {
                        0
                    }
                }
            })
            .collect();
        s.kit_counts = Some(counts);
    }

    /// Batch and assembly servers: collect parts into the batch or kit, and
    /// start it when it's complete.
    fn pull_collecting(&mut self, server: usize) {
        self.mark_server(server);
        let spec = &self.spec.servers[server];
        loop {
            if !self.servers[server].is_up() {
                return;
            }
            // A group kit: the first complete group waiting, brought to the
            // front of its queues.
            if let ServerKind::Assembly { by_group: true, .. } = spec.kind
                && self.servers[server].kit_group.is_none()
            {
                let Some(group) = self.next_group(server) else {
                    return;
                };
                self.servers[server].kit_group = Some(group);
            }
            // Collect what the batch or kit still needs.
            loop {
                // How many more of each part type it takes (batches take any).
                let staging = &self.servers[server].staging;
                let still: Vec<usize> = match &spec.kind {
                    ServerKind::Batch(n) => vec![*n as usize - staging.len()],
                    ServerKind::Assembly { recipe, .. } => {
                        let mut still = vec![0; self.spec.entities.len()];
                        let counts = self.servers[server].kit_counts.as_deref();
                        for (i, (e, count)) in recipe.iter().enumerate() {
                            // A count from a formula is none until the timed part is in.
                            let want = count.fixed().or(counts.map(|k| k[i])).unwrap_or(0);
                            still[*e] = (want as usize)
                                .saturating_sub(staging.iter().filter(|p| p.entity == *e).count());
                        }
                        still
                    }
                    ServerKind::Single => unreachable!("single servers don't collect"),
                };
                let batch = matches!(spec.kind, ServerKind::Batch(_));
                let kit_group = self.servers[server].kit_group;
                let staged = staging.len();
                let accepts = |part: &Part| {
                    if let Some((key, size)) = kit_group {
                        group_of(part).0 == key && staged < size as usize
                    } else if batch {
                        still[0] > 0
                    } else {
                        still[part.entity] > 0
                    }
                };
                let Some(conveyor) = self.choose_input(server, accepts) else {
                    break;
                };
                let part = self.take_head(conveyor);
                self.count_kit(server, &part);
                let s = &mut self.servers[server];
                s.staging.push(part);
                if s.staged_at.is_none() {
                    s.staged_at = Some(self.now);
                    if let Some(wait) = spec.batch_wait {
                        self.events.schedule(
                            self.now + wait.max_wait,
                            Event::BatchDue {
                                server,
                                since: self.now,
                            },
                        );
                    }
                }
                self.observer.record(
                    self.now,
                    TraceEvent::Collected {
                        part: part.id,
                        server,
                    },
                );
                self.after_departure(conveyor);
            }
            let s = &self.servers[server];
            let (complete, slots) = match &spec.kind {
                ServerKind::Batch(n) => {
                    // Full, or it has waited its longest with enough parts.
                    let enough = s.batch_due
                        && spec
                            .batch_wait
                            .is_some_and(|w| s.staging.len() >= w.min as usize);
                    (s.staging.len() == *n as usize || enough, s.staging.len())
                }
                ServerKind::Assembly { recipe, .. } => {
                    let total: u32 = match s.kit_group {
                        Some((_, size)) => size,
                        None => recipe
                            .iter()
                            .enumerate()
                            .map(|(i, (_, count))| {
                                count
                                    .fixed()
                                    .or(s.kit_counts.as_ref().map(|k| k[i]))
                                    .unwrap_or(0)
                            })
                            .sum(),
                    };
                    // Counts from a formula are known once the timed part is in.
                    let known = s.kit_counts.is_some()
                        || recipe.iter().all(|(_, count)| count.fixed().is_some());
                    (known && total > 0 && s.staging.len() == total as usize, 1)
                }
                ServerKind::Single => unreachable!(),
            };
            if !complete || s.free_slots() < slots {
                return;
            }
            if !self.resources_available(server) {
                if !self.servers[server].waiting_for_resources {
                    self.servers[server].waiting_for_resources = true;
                    self.resource_queue.push_back(server);
                }
                return;
            }
            let staged = std::mem::take(&mut self.servers[server].staging);
            self.servers[server].staged_at = None;
            self.servers[server].kit_group = None;
            self.servers[server].kit_counts = None;
            self.servers[server].batch_due = false;
            match &spec.kind {
                ServerKind::Batch(_) => self.start_batch(server, staged),
                ServerKind::Assembly {
                    makes, clock_of, ..
                } => {
                    for p in &staged {
                        self.observer
                            .record(self.now, TraceEvent::Consumed { part: p.id, server });
                    }
                    self.totals.consumed += staged.len() as u64;
                    // It keeps the clock and attributes of its earliest
                    // component, or its earliest of the type that keeps the
                    // clock (an order).
                    // (A group may lack that type: then the earliest of all.)
                    let keeper = staged
                        .iter()
                        .filter(|p| clock_of.is_none_or(|e| p.entity == e))
                        .min_by_key(|p| p.created)
                        .or_else(|| staged.iter().min_by_key(|p| p.created))
                        .expect("a kit has parts");
                    let part = Part {
                        id: self.next_part,
                        created: keeper.created,
                        entity: *makes,
                        attributes: keeper.attributes,
                        // It carries what its components carried.
                        carrying: staged.iter().fold([0; MAX_CARRIED], |mut sum, p| {
                            for (s, c) in sum.iter_mut().zip(p.carrying) {
                                *s += c;
                            }
                            sum
                        }),
                        // Its measures' clocks, like its attributes, are the keeper's,
                        // and so is the time it has spent; it costs what they all did.
                        starts: keeper.starts,
                        spent: Spent {
                            cost: staged.iter().fold([0.0; 4], |mut sum, p| {
                                for (s, c) in sum.iter_mut().zip(p.spent.cost) {
                                    *s += c;
                                }
                                sum
                            }),
                            ..keeper.spent
                        },
                        left: None,
                        group: None,
                    };
                    self.next_part += 1;
                    self.totals.assembled += 1;
                    // What its components carried, it carries (#223).
                    let riders: Vec<Part> = staged
                        .iter()
                        .flat_map(|p| self.riders.remove(&p.id).unwrap_or_default())
                        .collect();
                    if !riders.is_empty() {
                        self.riders.insert(part.id, riders);
                    }
                    self.observer.record(
                        self.now,
                        TraceEvent::Assembled {
                            part: part.id,
                            server,
                            entity: part.entity,
                        },
                    );
                    self.start_process(server, part, true);
                }
                ServerKind::Single => unreachable!(),
            }
        }
    }

    /// Starts a full batch: one process time and one set of units for all.
    fn start_batch(&mut self, server: usize, parts: Vec<Part>) {
        self.mark_server(server);
        for &(r, units) in &self.spec.servers[server].needs {
            self.dirty.resources.mark(r);
            self.resources[r].in_use += units;
            self.observer.record(
                self.now,
                TraceEvent::ResourceTaken {
                    resource: r,
                    units,
                    server,
                    part: parts[0].id,
                },
            );
        }
        let s = &mut self.servers[server];
        let entity = parts[0].entity;
        let first = s.idle_slot().expect("caller checked for free slots");
        let setup = self.setup(server, first, entity);
        self.refresh_readings();
        let s = &mut self.servers[server];
        // One time for the batch: a formula reads its first part.
        let total = setup
            + duration(time_for(
                self.spec.servers[server].process_time.get(entity),
                &parts[0],
                self.now,
                &self.variables,
                &mut s.rng,
                &mut s.not_times,
            ));
        // The batch waits for units that walk; the first slot holds them.
        let walk = self.walk_to(server, first);
        let total_with_walk = walk + total;
        for (i, mut part) in parts.into_iter().enumerate() {
            self.take_carried(server, &mut part);
            self.pick_up(server, part.id);
            let s = &mut self.servers[server];
            let slot = s.idle_slot().expect("caller checked for free slots");
            s.set_up_for[slot] = Some(entity);
            s.slots.set(
                slot,
                Slot::Busy {
                    part,
                    finish: self.now + total_with_walk,
                    total,
                    holds: i == 0,
                },
            );
            self.schedule_process_done(server, slot, self.now + total_with_walk);
            self.observer.record(
                self.now,
                TraceEvent::StartedProcess {
                    part: part.id,
                    server,
                    slot,
                },
            );
        }
        self.update_failure_clocks(server);
    }

    /// The setup a slot needs before a part of `entity` (zero if it's set
    /// up for it, or the server has no changeovers), counted; the slot is
    /// then set up for it.
    fn setup(&mut self, server: usize, slot: usize, entity: usize) -> SimTime {
        let s = &mut self.servers[server];
        let last = s.set_up_for[slot].replace(entity);
        let Some(changeover) = &self.spec.servers[server].changeover else {
            return SimTime::ZERO;
        };
        let Some(d) = last.and_then(|from| changeover.between(from, entity)) else {
            return SimTime::ZERO;
        };
        let setup = duration(s.changeover_rng.sample(d));
        s.changeovers += 1;
        s.setup_time += setup.as_secs_f64();
        setup
    }

    /// Whether every unit a start needs is free: `needs`, plus `takes` for
    /// each part it starts (a whole batch).
    fn resources_available(&self, server: usize) -> bool {
        let s = &self.spec.servers[server];
        s.needs
            .iter()
            .chain(&s.takes)
            .all(|&(r, _)| !self.short_of(server, r))
    }

    /// Whether resource `r` lacks the units a start at `server` needs of it:
    /// off shift, kept for a waiting repair, or too few free.
    fn short_of(&self, server: usize, r: usize) -> bool {
        let s = &self.spec.servers[server];
        let per_start = if let ServerKind::Batch(n) = s.kind {
            // The batch about to start: a partial one, after its longest wait, takes less.
            match self.servers[server].staging.len() {
                0 => n,
                staged => staged as u32,
            }
        } else {
            1
        };
        let needs: u32 = s.needs.iter().filter(|x| x.0 == r).map(|x| x.1).sum();
        let takes: u32 = s.takes.iter().filter(|x| x.0 == r).map(|x| x.1).sum();
        let units = needs + takes * per_start;
        // A repair waiting for a resource goes first: parts don't take it meanwhile.
        let repair_waits = self.repair_queue.iter().any(|&(server, mode)| {
            self.spec.servers[server].failures[mode]
                .needs
                .iter()
                .any(|&(x, _)| x == r)
        });
        self.resources[r].off_shift
            || repair_waits
            || self.resources[r].in_use + units > self.resources[r].capacity
    }

    /// A part starting at `server` takes the units in its `takes`, and carries them.
    fn take_carried(&mut self, server: usize, part: &mut Part) {
        for &(r, units) in &self.spec.servers[server].takes {
            self.dirty.resources.mark(r);
            self.resources[r].in_use += units;
            part.carrying[self.carried[r].expect("taken resources are carried")] += units;
        }
    }

    /// Gives back what a part carries of `resources` (all it carries, with
    /// `None`); waiting servers then try again.
    fn give_back(&mut self, part: &mut Part, resources: Option<&[usize]>) {
        let mut any = false;
        for r in 0..self.carried.len() {
            let Some(slot) = self.carried[r] else {
                continue;
            };
            if resources.is_some_and(|list| !list.contains(&r)) || part.carrying[slot] == 0 {
                continue;
            }
            self.dirty.resources.mark(r);
            self.resources[r].in_use -= part.carrying[slot];
            part.carrying[slot] = 0;
            any = true;
        }
        if any {
            self.serve_resource_queue();
        }
    }

    fn any_input_waiting(&self, server: usize) -> bool {
        let spec = self.spec;
        spec.servers[server]
            .inputs
            .iter()
            .any(|&c| self.head_may_go(c))
    }

    /// Units came back: waiting servers try again, in the order they
    /// started waiting. Those that still can't start queue up again, in the
    /// same order.
    fn serve_resource_queue(&mut self) {
        // Repairs first, in the order they started waiting.
        if !self.repair_queue.is_empty() {
            let repairs = std::mem::take(&mut self.repair_queue);
            for (server, mode) in repairs {
                if !self.start_repair(server, mode) {
                    self.repair_queue.push_back((server, mode));
                }
            }
        }
        let mut waiting = std::mem::take(&mut self.resource_queue);
        if self.spec.resources.iter().any(|r| !r.order.is_empty()) {
            let spec = self.spec;
            // Stable: servers no `order` lists keep the order they started waiting.
            let rank = |server: usize| {
                spec.servers[server]
                    .needs
                    .iter()
                    .filter_map(|&(r, _)| spec.resources[r].order.iter().position(|&s| s == server))
                    .min()
                    .unwrap_or(usize::MAX)
            };
            waiting.make_contiguous().sort_by_key(|&s| rank(s));
        }
        for server in waiting {
            self.mark_server(server);
            self.servers[server].waiting_for_resources = false;
            self.pull(server);
        }
    }

    /// The input conveyor whose head the server takes next, if any is
    /// waiting and `accepts` it.
    fn choose_input(&mut self, server: usize, accepts: impl Fn(&Part) -> bool) -> Option<usize> {
        let spec = self.spec;
        let inputs = &spec.servers[server].inputs;
        let waiting = |c: usize| self.head_may_go(c) && accepts(&self.conveyors[c].belt[0].part);
        match spec.servers[server].input_rule {
            InputRule::Single | InputRule::Priority => inputs.iter().copied().find(|&c| waiting(c)),
            // `min_by_key` keeps the first of equal keys: ties go to the input listed first.
            InputRule::FirstCome => inputs
                .iter()
                .copied()
                .filter(|&c| waiting(c))
                .min_by_key(|&c| self.conveyors[c].head_arrived.unwrap_or(SimTime::MAX)),
            InputRule::Lowest(a) | InputRule::Highest(a) => {
                let lowest = matches!(spec.servers[server].input_rule, InputRule::Lowest(_));
                // Ties go to the part that reached the end first.
                let key = |c: usize| {
                    let value = self.conveyors[c].belt[0].part.attributes[a];
                    let arrived = self.conveyors[c].head_arrived.unwrap_or(SimTime::MAX);
                    (if lowest { value } else { -value }, arrived)
                };
                inputs
                    .iter()
                    .copied()
                    .filter(|&c| waiting(c))
                    .min_by(|&x, &y| {
                        let (kx, ky) = (key(x), key(y));
                        kx.0.total_cmp(&ky.0).then(kx.1.cmp(&ky.1))
                    })
            }
            InputRule::RoundRobin => {
                let n = inputs.len();
                let start = self.servers[server].next_input;
                let i = (0..n)
                    .map(|k| (start + k) % n)
                    .find(|&i| waiting(inputs[i]))?;
                self.servers[server].next_input = (i + 1) % n;
                Some(inputs[i])
            }
        }
    }

    fn start_process(&mut self, server: usize, mut part: Part, holds: bool) {
        self.mark_server(server);
        if holds {
            for &(r, units) in &self.spec.servers[server].needs {
                self.dirty.resources.mark(r);
                self.resources[r].in_use += units;
                self.observer.record(
                    self.now,
                    TraceEvent::ResourceTaken {
                        resource: r,
                        units,
                        server,
                        part: part.id,
                    },
                );
            }
        }
        self.take_carried(server, &mut part);
        let slot = self.servers[server]
            .idle_slot()
            .expect("caller checked for a free slot");
        // A part taken out of service earlier does what it had left.
        let total = match part.left.take() {
            Some(left) => left,
            None => {
                let setup = self.setup(server, slot, part.entity);
                self.refresh_readings();
                let s = &mut self.servers[server];
                setup
                    + duration(time_for(
                        self.spec.servers[server].process_time.get(part.entity),
                        &part,
                        self.now,
                        &self.variables,
                        &mut s.rng,
                        &mut s.not_times,
                    ))
            }
        };
        // Riders get on once the time is known, so a formula can count
        // them as they wait (`waiting.parts`).
        self.pick_up(server, part.id);
        // Units that walk come first; the part waits for them in its slot.
        let walk = if holds {
            self.walk_to(server, slot)
        } else {
            SimTime::ZERO
        };
        let s = &mut self.servers[server];
        s.slots.set(
            slot,
            Slot::Busy {
                part,
                finish: self.now + walk + total,
                total,
                holds,
            },
        );
        self.schedule_process_done(server, slot, self.now + walk + total);
        self.observer.record(
            self.now,
            TraceEvent::StartedProcess {
                part: part.id,
                server,
                slot,
            },
        );
        self.update_failure_clocks(server);
    }

    fn schedule_process_done(&mut self, server: usize, slot: usize, at: SimTime) {
        let s = &mut self.servers[server];
        s.slot_generation[slot] += 1;
        let generation = s.slot_generation[slot];
        self.events.schedule(
            at,
            Event::ProcessDone {
                server,
                slot,
                generation,
            },
        );
    }

    fn process_done(&mut self, server: usize, slot: usize) {
        self.mark_server(server);
        let spec = &self.spec.servers[server];
        let Slot::Busy {
            mut part,
            holds,
            total,
            ..
        } = self.servers[server].slots[slot]
        else {
            unreachable!("a current ProcessDone event belongs to a busy slot");
        };
        // A start (one part, a batch or a kit) brings failures counted in
        // parts one closer.
        if holds {
            for f in self.servers[server]
                .failures
                .iter_mut()
                .filter(|f| f.by_parts)
            {
                f.parts_left = f.parts_left.saturating_sub(1);
            }
        }
        // Setup and processing; time suspended by a failure is waiting.
        if spec.value_added {
            part.spent.value_added += total.as_secs_f64();
        } else {
            part.spent.other_processing += total.as_secs_f64();
        }
        // Its cost: the slot's, and the units the server holds (a batch's
        // shared by its parts).
        if let Some(pc) = &self.spec.part_costs {
            let per_start = match spec.kind {
                ServerKind::Batch(n) => f64::from(n),
                _ => 1.0,
            };
            let units: f64 = spec
                .needs
                .iter()
                .map(|&(r, n)| f64::from(n) * pc.resources[r])
                .sum();
            let cost = (pc.servers[server] + units / per_start) * total.as_secs_f64();
            part.spent.cost[if spec.value_added {
                VALUE_ADDED
            } else {
                OTHER_PROCESSING
            }] += cost;
            self.charged += cost;
        }
        if holds {
            for (r, unit) in self.take_walkers(server, slot) {
                self.resources[r].units[unit].free = true;
            }
            for &(r, units) in &spec.needs {
                self.dirty.resources.mark(r);
                self.resources[r].in_use -= units;
                self.observer.record(
                    self.now,
                    TraceEvent::ResourceReturned {
                        resource: r,
                        units,
                        server,
                        part: part.id,
                    },
                );
            }
        }
        self.observer.record(
            self.now,
            TraceEvent::FinishedProcess {
                part: part.id,
                server,
            },
        );
        self.set_attributes(&mut part, Node::Server(server));
        let gives_back = &spec.gives_back;
        if !gives_back.is_empty() {
            self.give_back(&mut part, Some(gives_back));
        }
        if let Some(queue) = spec.drops_off {
            self.drop_off(part.id, queue);
        }
        // A split part becomes several, which leave one by one, keeping the
        // time the original arrived and its attributes.
        let part = match spec.splits_into.as_slice() {
            [] => part,
            into => {
                // How many of each type, in order (#321): one group.
                let counts: Vec<(usize, u32)> = into
                    .iter()
                    .map(|(entity, count)| (*entity, self.servers[server].split_rng.count(count)))
                    .collect();
                let n: u32 = counts.iter().map(|&(_, k)| k).sum();
                self.observer.record(
                    self.now,
                    TraceEvent::Consumed {
                        part: part.id,
                        server,
                    },
                );
                self.totals.consumed += 1;
                self.totals.split += u64::from(n);
                let group = (part.id, n);
                let mut children: VecDeque<Part> = counts
                    .iter()
                    .flat_map(|&(entity, k)| std::iter::repeat_n(entity, k as usize))
                    .map(|entity| {
                        let child = Part {
                            id: self.next_part,
                            created: part.created,
                            entity,
                            attributes: part.attributes,
                            carrying: [0; MAX_CARRIED],
                            starts: part.starts,
                            // Its times are the split part's; its cost, a share.
                            spent: Spent {
                                cost: part.spent.cost.map(|c| c / f64::from(n)),
                                ..part.spent
                            },
                            left: None,
                            group: Some(group),
                        };
                        self.next_part += 1;
                        self.observer.record(
                            self.now,
                            TraceEvent::Split {
                                part: child.id,
                                server,
                                entity,
                            },
                        );
                        child
                    })
                    .collect();
                let mut first = children
                    .pop_front()
                    .expect("validated: splits make at least one part");
                // The first part made carries what the split part carried,
                // parts picked up too (#223).
                first.carrying = part.carrying;
                if let Some(riders) = self.riders.remove(&part.id) {
                    self.riders.insert(first.id, riders);
                }
                self.servers[server].split_rest[slot] = children;
                first
            }
        };
        self.refresh_readings();
        let s = &mut self.servers[server];
        let target = pick_output(
            &spec.routing,
            &spec.outputs,
            &part,
            self.now,
            &self.variables,
            &mut s.routing_rng,
            &mut s.next_output,
        );
        s.slots.set(slot, Slot::Blocked { part, target });
        s.blocked_order.push_back(slot);
        self.station_done(server);
        self.update_failure_clocks(server);
        // Servers already waiting for the units it gave back get them before
        // it takes its next part (which would otherwise always win).
        if !self.spec.servers[server].needs.is_empty() {
            self.serve_resource_queue();
        }
        self.release_blocked(server);
    }

    /// Moves finished parts onto their outgoing conveyors where there's
    /// room, then takes new parts into the freed slots.
    fn release_blocked(&mut self, server: usize) {
        self.mark_server(server);
        if !self.servers[server].is_up() {
            return;
        }
        // A paced line's stations only let parts go when the line moves.
        if let Some(line) = self.line_of[server]
            && !self.lines[line].moving
        {
            return;
        }
        let spec = &self.spec.servers[server];
        let outputs = &spec.outputs;
        // In finishing order; sending a part never touches this server's
        // blocked list, so walking it by index is safe (and allocation-free).
        // With one way out, every part waits for the same room.
        let one_way = outputs.len() == 1;
        let mut i = 0;
        while i < self.servers[server].blocked_order.len() {
            let slot = self.servers[server].blocked_order[i];
            let Slot::Blocked { part, target } = self.servers[server].slots[slot] else {
                unreachable!("blocked_order only holds blocked slots");
            };
            if self.try_send(part, target, outputs, &spec.routing) {
                let s = &mut self.servers[server];
                s.processed += 1;
                if let Some(next) = s.split_rest[slot].pop_front() {
                    self.refresh_readings();
                    let s = &mut self.servers[server];
                    // The next part of a split takes its place and tries at once.
                    let target = pick_output(
                        &spec.routing,
                        outputs,
                        &next,
                        self.now,
                        &self.variables,
                        &mut s.routing_rng,
                        &mut s.next_output,
                    );
                    s.slots.set(slot, Slot::Blocked { part: next, target });
                } else {
                    s.blocked_order.remove(i);
                    s.slots.set(slot, Slot::Idle);
                }
            } else if one_way && target.is_some() {
                break; // no room for this one, so none for the rest
            } else {
                i += 1;
            }
        }
        // Wait for each distinct target the remaining parts need, once.
        let mut i = 0;
        while i < self.servers[server].blocked_order.len() {
            let target_of = |sim: &Self, k: usize| match sim.servers[server].slots
                [sim.servers[server].blocked_order[k]]
            {
                Slot::Blocked { target, .. } => target,
                _ => unreachable!("blocked_order only holds blocked slots"),
            };
            let target = target_of(self, i);
            if (0..i).all(|k| target_of(self, k) != target) {
                self.wait_for(target, outputs);
            }
            if one_way && target.is_some() {
                break;
            }
            i += 1;
        }
        self.request_pull(server);
    }

    fn update_failure_clocks(&mut self, server: usize) {
        let s = &mut self.servers[server];
        let up = s.is_up();
        let busy = s.any_busy();
        for (mode, f) in self.spec.servers[server].failures.iter().enumerate() {
            let state = &mut s.failures[mode];
            if state.by_parts {
                // Due once the count is reached, and happens at once (after
                // the events already scheduled for now, like the other parts
                // of a batch finishing) while the server is up.
                match (state.running_since.is_some(), up && state.parts_left == 0) {
                    (true, false) => {
                        state.running_since = None;
                        state.generation += 1;
                    }
                    (false, true) => {
                        state.running_since = Some(self.now);
                        state.generation += 1;
                        self.events.schedule(
                            self.now,
                            Event::Failure {
                                server,
                                mode,
                                generation: state.generation,
                            },
                        );
                    }
                    _ => {}
                }
                continue;
            }
            let should_run = up
                && match f.clock {
                    FailureClock::ClockTime => true,
                    FailureClock::BusyTime => busy,
                    FailureClock::Parts => unreachable!("handled above"),
                };
            match (state.running_since, should_run) {
                (Some(since), false) => {
                    state.remaining = state.remaining - (self.now - since);
                    state.running_since = None;
                    state.generation += 1; // cancel the scheduled failure
                }
                (None, true) => {
                    state.running_since = Some(self.now);
                    state.generation += 1;
                    self.events.schedule(
                        self.now + state.remaining,
                        Event::Failure {
                            server,
                            mode,
                            generation: state.generation,
                        },
                    );
                }
                _ => {}
            }
        }
    }

    fn fail(&mut self, server: usize, mode: usize) {
        self.mark_server(server);
        let now = self.now;
        let on_failure = self.spec.servers[server].failures[mode].on_failure;
        let s = &mut self.servers[server];
        let state = &mut s.failures[mode];
        state.remaining = SimTime::ZERO;
        state.running_since = None;
        state.generation += 1;
        s.down_for = Some(mode);
        s.down_since = now;
        s.failure_count += 1;
        self.observer.record(
            now,
            TraceEvent::Failed {
                server,
                failure: mode,
            },
        );
        if on_failure == OnFailure::Scrap {
            self.scrap_in_hand(server);
        } else {
            self.suspend_slots(server, on_failure);
        }
        if !self.start_repair(server, mode) {
            self.repair_queue.push_back((server, mode));
        }
        self.update_failure_clocks(server);
    }

    /// Starts a failure's repair if the units it needs are free (it holds
    /// them until it's done); false if it has to wait for them.
    fn start_repair(&mut self, server: usize, mode: usize) -> bool {
        let needs = &self.spec.servers[server].failures[mode].needs;
        if !needs.iter().all(|&(r, units)| {
            !self.resources[r].off_shift
                && self.resources[r].in_use + units <= self.resources[r].capacity
        }) {
            return false;
        }
        for &(r, units) in needs {
            self.dirty.resources.mark(r);
            self.resources[r].in_use += units;
        }
        let s = &mut self.servers[server];
        let downtime = s.failures[mode]
            .downtime_rng
            .sample(&self.spec.servers[server].failures[mode].downtime);
        self.events.schedule(
            self.now + duration(downtime),
            Event::Repair { server, mode },
        );
        true
    }

    /// A failure scraps the parts in hand: each leaves the model, lost, and
    /// gives back the units it held or carried.
    fn scrap_in_hand(&mut self, server: usize) {
        let spec = &self.spec.servers[server];
        let mut freed = false;
        for slot in 0..self.servers[server].slots.len() {
            let (mut part, holds) = match self.servers[server].slots[slot] {
                Slot::Busy { part, holds, .. } | Slot::Suspended { part, holds, .. } => {
                    (part, holds)
                }
                _ => continue,
            };
            if holds {
                for (r, unit) in self.take_walkers(server, slot) {
                    self.resources[r].units[unit].free = true;
                }
                for &(r, units) in &spec.needs {
                    self.dirty.resources.mark(r);
                    self.resources[r].in_use -= units;
                    self.observer.record(
                        self.now,
                        TraceEvent::ResourceReturned {
                            resource: r,
                            units,
                            server,
                            part: part.id,
                        },
                    );
                    freed = true;
                }
            }
            let st = &mut self.servers[server];
            st.slots.set(slot, Slot::Idle);
            st.slot_generation[slot] += 1; // cancel its ProcessDone
            st.scrapped += 1;
            self.totals.lost += 1;
            self.lose_riders(part.id);
            self.observer.record(
                self.now,
                TraceEvent::Scrapped {
                    part: part.id,
                    server,
                },
            );
            // What it carried comes back too (waiting servers try again).
            self.give_back(&mut part, None);
        }
        if freed {
            self.serve_resource_queue();
        }
    }

    fn repair(&mut self, server: usize, mode: usize) {
        self.mark_server(server);
        let needs = &self.spec.servers[server].failures[mode].needs;
        for &(r, units) in needs {
            self.dirty.resources.mark(r);
            self.resources[r].in_use -= units;
        }
        let s = &mut self.servers[server];
        s.down_for = None;
        let stop = (self.now - s.down_since).as_secs_f64();
        s.stops.add(stop);
        let state = &mut s.failures[mode];
        (state.remaining, state.parts_left) = draw_uptime(
            &mut state.uptime_rng,
            &self.spec.servers[server].failures[mode].uptime,
        );
        self.observer.record(
            self.now,
            TraceEvent::Repaired {
                server,
                failure: mode,
            },
        );
        // Off shift, paused parts wait for the next shift.
        if !self.servers[server].off_shift {
            self.resume_slots(server);
        }
        self.update_failure_clocks(server);
        self.release_blocked(server);
        if !needs.is_empty() {
            self.serve_resource_queue();
        }
    }

    // --- Sinks ---

    /// A part starting its processing at `server` takes what waits in the
    /// server's pickup queue, up to its limit (#223).
    fn pick_up(&mut self, server: usize, by: PartId) {
        let Some(pick) = self.spec.servers[server].picks_up else {
            return;
        };
        let mut carried = self.riders.get(&by).map_or(0, Vec::len);
        let mut took = false;
        while (carried as u64) < u64::from(pick.up_to)
            && !self.conveyors[pick.from].belt.is_empty()
            && self.head_may_go(pick.from)
        {
            let rider = self.take_head(pick.from);
            self.observer.record(
                self.now,
                TraceEvent::PickedUp {
                    part: rider.id,
                    by,
                    server,
                },
            );
            self.riders.entry(by).or_default().push(rider);
            carried += 1;
            took = true;
        }
        if took {
            self.after_departure(pick.from);
        }
    }

    /// Everything `by` carries leaves by `queue`, in the order picked up (#223).
    fn drop_off(&mut self, by: PartId, queue: usize) {
        for rider in self.riders.remove(&by).unwrap_or_default() {
            self.observer.record(
                self.now,
                TraceEvent::DroppedOff {
                    part: rider.id,
                    by,
                    conveyor: Some(queue),
                },
            );
            let entered = self.try_enter(queue, rider);
            debug_assert!(entered, "validated: a drop-off queue has no capacity limit");
        }
    }

    /// The part carrying them left the model lost: so do they (#223).
    fn lose_riders(&mut self, by: PartId) {
        for mut rider in self.riders.remove(&by).unwrap_or_default() {
            self.totals.lost += 1;
            self.observer.record(
                self.now,
                TraceEvent::DroppedOff {
                    part: rider.id,
                    by,
                    conveyor: None,
                },
            );
            self.give_back(&mut rider, None);
            self.lose_riders(rider.id);
        }
    }

    fn exit(&mut self, sink: usize, mut part: Part) {
        // Validation rules this out; give back anything still carried anyway.
        self.give_back(&mut part, None);
        // Parts it still carries leave with it (#223).
        for rider in self.riders.remove(&part.id).unwrap_or_default() {
            self.exit(sink, rider);
        }
        self.sink_exited[sink] += 1;
        self.totals.exited += 1;
        let time = (self.now - part.created).as_secs_f64();
        self.sink_times[sink].add(time);
        let spent = &mut self.sink_spent[sink];
        spent[0].add(part.spent.value_added);
        spent[1].add(part.spent.other_processing);
        spent[2].add(part.spent.travel);
        for (k, cost) in part.spent.cost.iter().enumerate() {
            spent[3 + k].add(*cost);
        }
        let by_type = &mut self.sink_by_type[sink][part.entity];
        by_type.0 += 1;
        by_type.1.add(time);
        self.set_attributes(&mut part, Node::Sink(sink));
        self.observer.record(
            self.now,
            TraceEvent::Exited {
                part: part.id,
                sink,
            },
        );
    }

    // --- Statistics ---

    fn mark_server(&mut self, server: usize) {
        self.dirty.servers.mark(server);
    }

    fn mark_conveyor(&mut self, conveyor: usize) {
        self.dirty.conveyors.mark(conveyor);
    }

    /// What a server's time averages should hold now: off, busy, blocked,
    /// failed, waiting for resources, overtime, slots on duty in overtime,
    /// parts.
    fn server_sample(&self, server: usize) -> [u64; 8] {
        let s = &self.servers[server];
        // Slots whose part waits for units walking there: not busy yet.
        let walkers = self.walkers[server].iter().any(|w| !w.is_empty());
        let walking = if s.is_up() && walkers {
            s.slots
                .iter()
                .filter(|x| matches!(x, Slot::Busy { finish, total, .. } if *finish - *total > self.now))
                .count() as u64
        } else {
            0
        };
        let capacity = u64::from(self.spec.servers[server].capacity);
        // Slots it could work with: none off shift; with a capacity by time
        // of day, those open now, or more while closed ones finish a part.
        let available = if s.off_shift {
            0
        } else if self.spec.servers[server].capacity_by_time.is_some() {
            s.open.max(s.slots.in_use()) as u64
        } else {
            capacity
        };
        let off = capacity - available;
        let (busy, blocked, failed) = if s.off_shift {
            (0, 0, 0)
        } else if s.is_up() {
            (s.slots.busy as u64 - walking, s.slots.blocked as u64, 0)
        } else {
            (0, 0, available)
        };
        let split = if self.spec.servers[server].splits_into.is_empty() {
            0
        } else {
            s.split_rest.iter().map(VecDeque::len).sum::<usize>()
        };
        [
            off,
            busy,
            blocked,
            failed,
            u64::from(s.waiting_for_resources || walking > 0),
            u64::from(s.closing),
            if s.closing { available } else { 0 },
            (s.slots.in_use() + s.staging.len() + split) as u64,
        ]
    }

    /// What a conveyor's time averages should hold now: parts, empty, full.
    fn conveyor_sample(&self, conveyor: usize) -> [u64; 3] {
        let n = self.conveyors[conveyor].occupancy() as u64;
        let capacity = u64::from(self.spec.conveyors[conveyor].capacity);
        [n, u64::from(n == 0), u64::from(n >= capacity)]
    }

    fn sample_server(&mut self, server: usize) {
        let now = self.now;
        let [
            off,
            busy,
            blocked,
            failed,
            waiting,
            overtime,
            overtime_units,
            parts,
        ] = self.server_sample(server);
        let s = &mut self.servers[server];
        s.off.set(now, off);
        s.busy.set(now, busy);
        s.blocked.set(now, blocked);
        s.failed.set(now, failed);
        s.waiting.set(now, waiting);
        s.overtime.set(now, overtime);
        s.overtime_units.set(now, overtime_units);
        s.parts.set(now, parts);
    }

    fn sample_conveyor(&mut self, conveyor: usize) {
        let now = self.now;
        let [n, empty, full] = self.conveyor_sample(conveyor);
        let c = &mut self.conveyors[conveyor];
        c.parts.set(now, n);
        c.empty.set(now, empty);
        c.full.set(now, full);
    }

    /// What a resource's time averages should hold now: busy, walking, off
    /// duty, overtime, units on duty in overtime.
    fn resource_sample(&self, r: usize) -> [u64; 5] {
        let (res, spec) = (&self.resources[r], &self.spec.resources[r]);
        // Units held off shift (a part paused on the bench overnight)
        // count as off shift, not busy.
        let busy = if res.off_shift { 0 } else { res.in_use };
        let walking = res.units.iter().filter(|u| u.until > self.now).count();
        // With a capacity by time of day: units off duty, of the most
        // there are (units finishing a part count as on duty).
        let working = res.capacity.max(res.in_use).min(spec.capacity);
        let (off, on_duty) = match spec.capacity_by_time {
            Some(_) if res.off_shift => (spec.capacity, working),
            Some(_) => (spec.capacity - working, working),
            None => (u32::from(res.off_shift), spec.capacity),
        };
        [
            u64::from(busy),
            walking as u64,
            u64::from(off),
            u64::from(res.closing),
            if res.closing { u64::from(on_duty) } else { 0 },
        ]
    }

    /// What a fleet's time averages should hold now: vehicles busy, driving
    /// empty and failed, the fleet off shift, vehicles on break.
    fn fleet_sample(&self, fleet: usize) -> [u64; 5] {
        let f = &self.fleets[fleet];
        let (mut busy, mut empty, mut failed) = (0, 0, 0);
        for v in &f.vehicles {
            busy += usize::from(v.busy());
            empty += u64::from(matches!(v.phase, Phase::ToPickup | Phase::Parking));
            failed += u64::from(v.phase == Phase::Down);
        }
        // On break: those not on duty, less those finishing a trip.
        let on_break = if f.off_shift {
            0
        } else {
            f.vehicles.len() - f.on_duty.max(busy).min(f.vehicles.len())
        };
        [
            busy as u64,
            empty,
            failed,
            u64::from(f.off_shift),
            on_break as u64,
        ]
    }

    /// Whether to look at the source again after the next event: while it
    /// holds a part, what it would have received adds up.
    fn sample_source(&mut self, source: usize) -> bool {
        let now = self.now;
        let s = &mut self.sources[source];
        s.blocked.set(now, u64::from(!s.held.is_empty()));
        s.on_order_avg.set(now, s.on_order);
        if s.holding && now > s.held_since {
            let spec = &self.spec.sources[source];
            s.held_back += expected_arrivals(spec, &s.day_factors, s.held_since, now);
        }
        s.holding = !s.held.is_empty() && !s.off_shift;
        s.held_since = now;
        s.holding
    }

    /// Whether to look at the resource again after the next event: units get
    /// where they're walking to with no change here.
    fn sample_resource(&mut self, resource: usize) -> bool {
        let now = self.now;
        let [busy, walking, off, overtime, overtime_units] = self.resource_sample(resource);
        let r = &mut self.resources[resource];
        r.busy.set(now, busy);
        r.walking.set(now, walking);
        r.off.set(now, off);
        r.overtime.set(now, overtime);
        r.overtime_units.set(now, overtime_units);
        walking > 0
    }

    fn sample_fleet(&mut self, fleet: usize) {
        let now = self.now;
        let [busy, empty, failed, off, on_break] = self.fleet_sample(fleet);
        let f = &mut self.fleets[fleet];
        f.busy.set(now, busy);
        f.empty.set(now, empty);
        f.failed.set(now, failed);
        f.off.set(now, off);
        f.on_break.set(now, on_break);
    }

    /// Samples the marked objects of a kind. Those `sample` says true for
    /// stay marked for the next event.
    fn sample_marked(
        &mut self,
        kind: impl Fn(&mut Dirty) -> &mut Marks,
        sample: impl Fn(&mut Self, usize) -> bool,
    ) {
        if kind(&mut self.dirty).list.is_empty() {
            return;
        }
        let mut marks = std::mem::take(kind(&mut self.dirty));
        marks.list.retain(|&object| {
            let again = sample(self, object);
            marks.marked[object] = again;
            again
        });
        *kind(&mut self.dirty) = marks;
    }

    /// Brings the time averages up to now. Called after every event, so
    /// they're exact, but only for what's marked (its state may have
    /// changed) and the paced lines, few in any model. A time average whose
    /// value didn't change gives the same exact (integer) area whether it's
    /// set again or not.
    fn sample_state(&mut self) {
        let now = self.now;
        if std::mem::take(&mut self.dirty.all) {
            self.dirty.sources.mark_all();
            self.dirty.servers.mark_all();
            self.dirty.conveyors.mark_all();
            self.dirty.fleets.mark_all();
            self.dirty.resources.mark_all();
        }
        #[cfg(debug_assertions)]
        self.check_unmarked();
        self.sample_marked(|d| &mut d.sources, Self::sample_source);
        self.sample_marked(
            |d| &mut d.servers,
            |sim, server| {
                sim.sample_server(server);
                if !sim.servers[server].waiting_on.is_empty() {
                    sim.dirty.waits.mark(server);
                }
                false
            },
        );
        self.sample_marked(
            |d| &mut d.conveyors,
            |sim, conveyor| {
                sim.sample_conveyor(conveyor);
                false
            },
        );
        for (i, spec) in self.spec.lines.iter().enumerate() {
            // Waiting for a station counts as stopped only while on shift.
            let off = spec.stations.iter().any(|&s| self.servers[s].off_shift);
            let l = &mut self.lines[i];
            l.stopped
                .set(now, u64::from(l.waiting_since.is_some() && !off));
            l.on.set(now, u64::from(!off));
        }
        self.sample_marked(|d| &mut d.waits, Self::sample_waiting_on);
        self.sample_tracks();
        self.sample_marked(
            |d| &mut d.fleets,
            |sim, fleet| {
                sim.sample_fleet(fleet);
                false
            },
        );
        self.sample_marked(|d| &mut d.resources, Self::sample_resource);
    }

    /// Whether units are on their way to the server for a part in it.
    fn units_walking_to(&self, server: usize) -> bool {
        self.servers[server].is_up() && self.walkers[server].iter().any(|w| !w.is_empty())
    }

    /// A server's waiting for each resource it uses (#318): for one alone,
    /// or for several at once. Whether to look again after the next event:
    /// while it waits, another server taking units can make one short
    /// without touching this one.
    fn sample_waiting_on(&mut self, server: usize) -> bool {
        let now = self.now;
        let walking = self.units_walking_to(server);
        let s = &self.servers[server];
        // The resources holding it up: short, or walking there.
        let holds = |k: usize| {
            let r = s.waiting_on[k].0;
            let walks_here = walking
                && self.walkers[server]
                    .iter()
                    .flatten()
                    .any(|&(x, i)| x == r && self.resources[r].units[i].until > now);
            walks_here || (s.waiting_for_resources && self.short_of(server, r))
        };
        let mut count = 0;
        let mut alone = None;
        for k in 0..s.waiting_on.len() {
            if holds(k) {
                count += 1;
                alone = Some(k);
            }
        }
        let s = &mut self.servers[server];
        for (k, (_, w)) in s.waiting_on.iter_mut().enumerate() {
            w.set(now, u64::from(count == 1 && alone == Some(k)));
        }
        s.waiting_on_several.set(now, u64::from(count > 1));
        walking || s.waiting_for_resources
    }

    /// In debug builds (every test): what wasn't marked must still hold the
    /// values it was last sampled with, or a change somewhere forgot to mark
    /// it.
    #[cfg(debug_assertions)]
    fn check_unmarked(&self) {
        for server in 0..self.servers.len() {
            if self.dirty.servers.marked[server] {
                continue;
            }
            let s = &self.servers[server];
            let held = [
                s.off.current(),
                s.busy.current(),
                s.blocked.current(),
                s.failed.current(),
                s.waiting.current(),
                s.overtime.current(),
                s.overtime_units.current(),
                s.parts.current(),
            ];
            assert_eq!(
                held,
                self.server_sample(server),
                "server {server} changed at {:?} without being marked",
                self.now
            );
            assert!(
                self.dirty.waits.marked[server]
                    || s.waiting_on.is_empty()
                    || !(s.waiting_for_resources || self.units_walking_to(server)),
                "server {server} waits for resources at {:?} without being marked",
                self.now
            );
        }
        for conveyor in 0..self.conveyors.len() {
            if self.dirty.conveyors.marked[conveyor] {
                continue;
            }
            let c = &self.conveyors[conveyor];
            let held = [c.parts.current(), c.empty.current(), c.full.current()];
            assert_eq!(
                held,
                self.conveyor_sample(conveyor),
                "conveyor {conveyor} changed at {:?} without being marked",
                self.now
            );
        }
        for source in (0..self.sources.len()).filter(|&s| !self.dirty.sources.marked[s]) {
            let s = &self.sources[source];
            assert!(
                s.blocked.current() == u64::from(!s.held.is_empty())
                    && s.on_order_avg.current() == s.on_order
                    && (s.held.is_empty() || s.off_shift),
                "source {source} changed at {:?} without being marked",
                self.now
            );
        }
        for r in (0..self.resources.len()).filter(|&r| !self.dirty.resources.marked[r]) {
            let x = &self.resources[r];
            let held = [
                x.busy.current(),
                x.walking.current(),
                x.off.current(),
                x.overtime.current(),
                x.overtime_units.current(),
            ];
            assert_eq!(
                held,
                self.resource_sample(r),
                "resource {r} changed at {:?} without being marked",
                self.now
            );
        }
        for fleet in (0..self.fleets.len()).filter(|&f| !self.dirty.fleets.marked[f]) {
            let f = &self.fleets[fleet];
            let held = [
                f.busy.current(),
                f.empty.current(),
                f.failed.current(),
                f.off.current(),
                f.on_break.current(),
            ];
            assert_eq!(
                held,
                self.fleet_sample(fleet),
                "fleet {fleet} changed at {:?} without being marked",
                self.now
            );
        }
    }

    fn reset_statistics(&mut self) {
        self.sample_state();
        let now = self.now;
        for s in &mut self.sources {
            s.created = 0;
            s.lost = 0;
            s.orders = 0;
            s.held_back = 0.0;
            s.blocked.reset(now);
            s.on_order_avg.reset(now);
        }
        for s in &mut self.servers {
            s.processed = 0;
            s.failure_count = 0;
            s.preempted = 0;
            s.scrapped = 0;
            s.stops = Tally::default();
            s.changeovers = 0;
            s.setup_time = 0.0;
            s.busy.reset(now);
            s.blocked.reset(now);
            s.failed.reset(now);
            s.waiting.reset(now);
            for (_, w) in &mut s.waiting_on {
                w.reset(now);
            }
            s.waiting_on_several.reset(now);
            s.off.reset(now);
            s.overtime.reset(now);
            s.overtime_units.reset(now);
            s.parts.reset(now);
        }
        for l in &mut self.lines {
            l.moves = 0;
            l.stops = 0;
            l.stopped.reset(now);
            l.on.reset(now);
            l.stopped_by.iter_mut().for_each(|n| *n = 0);
        }
        for f in &mut self.fleets {
            f.trips = 0;
            f.delivered = 0;
            f.failure_count = 0;
            f.busy.reset(now);
            f.empty.reset(now);
            f.failed.reset(now);
            f.off.reset(now);
            f.on_break.reset(now);
        }
        for r in &mut self.resources {
            r.busy.reset(now);
            r.walked = 0.0;
            r.walking.reset(now);
            r.off.reset(now);
            r.overtime.reset(now);
            r.overtime_units.reset(now);
        }
        for c in &mut self.conveyors {
            c.entered = 0;
            c.time = Tally::default();
            c.time_by_type
                .iter_mut()
                .for_each(|t| *t = Tally::default());
            if let Some(times) = &mut c.times {
                *times = Histogram::default();
            }
            c.within_target = 0;
            c.gave_up = 0;
            c.within_target_by_type.iter_mut().for_each(|n| *n = 0);
            c.gave_up_by_type.iter_mut().for_each(|n| *n = 0);
            c.pickup_wait = Tally::default();
            c.requeued = Tally::default();
            c.parts.reset(now);
            c.full.reset(now);
            c.empty.reset(now);
        }
        self.sink_exited.iter_mut().for_each(|n| *n = 0);
        self.sink_times
            .iter_mut()
            .for_each(|t| *t = Tally::default());
        self.sink_spent
            .iter_mut()
            .for_each(|s| *s = Default::default());
        self.charged = 0.0;
        for types in &mut self.sink_by_type {
            types.iter_mut().for_each(|t| *t = (0, Tally::default()));
        }
        self.measuring.reset();
        let now = self.now;
        self.variable_averages.iter_mut().for_each(|v| v.reset(now));
        self.tracks.iter_mut().for_each(|(_, t)| t.reset(now));
    }

    /// The formulas followed over time, after the event that may have
    /// changed what they read (the parts in places, the variables).
    fn sample_tracks(&mut self) {
        if self.tracks.is_empty() {
            return;
        }
        self.refresh_readings();
        for k in 0..self.tracks.len() {
            let MeasureKind::Track { value, .. } = &self.spec.measures[self.tracks[k].0].kind
            else {
                unreachable!("tracks are track measures");
            };
            let v = value.eval(&[], 0, self.now, &self.variables, &mut self.hold_rng);
            self.tracks[k].1.set(self.now, v);
            self.track_paths[k].set(self.now, v);
        }
    }

    fn result(&self) -> ReplicationResult {
        let in_system = self.sources.iter().map(|s| s.held.len()).sum::<usize>()
            + self
                .servers
                .iter()
                .flat_map(|s| &s.split_rest)
                .map(VecDeque::len)
                .sum::<usize>()
            + self.servers.iter().map(|s| s.staging.len()).sum::<usize>()
            + self.servers.iter().map(|s| s.slots.in_use()).sum::<usize>()
            + self.conveyors.iter().map(|c| c.occupancy()).sum::<usize>()
            + self.riders.values().map(Vec::len).sum::<usize>();
        ReplicationResult {
            replication: self.replication,
            measured: self.spec.experiment.run_length.as_secs_f64(),
            sources: self
                .sources
                .iter()
                .map(|s| SourceResult {
                    created: s.created,
                    lost: s.lost,
                    blocked: s.blocked.mean(),
                    held_back: s.held_back,
                    orders: s.orders,
                    on_order: s.on_order_avg.mean(),
                })
                .collect(),
            servers: self
                .servers
                .iter()
                .zip(&self.spec.servers)
                .map(|(s, spec)| {
                    let capacity = f64::from(spec.capacity);
                    let off_shift = s.off.mean() / capacity;
                    // States are shares of the time the server could work:
                    // all of it, or its shifts if it has a schedule.
                    let on = working_share(off_shift);
                    let busy = s.busy.mean() / capacity / on;
                    let blocked = s.blocked.mean() / capacity / on;
                    let failed = s.failed.mean() / capacity / on;
                    ServerResult {
                        idle: (1.0 - busy - blocked - failed).max(0.0),
                        off_shift,
                        busy,
                        blocked,
                        failed,
                        processed: s.processed,
                        failures: s.failure_count,
                        preempted: s.preempted,
                        scrapped: s.scrapped,
                        mean_stop: (s.stops.count > 0).then(|| s.stops.mean()),
                        waiting_for_resources: s.waiting.mean() / on,
                        waiting_for: s
                            .waiting_on
                            .iter()
                            .map(|(r, w)| (*r, w.mean() / on))
                            .collect(),
                        waiting_for_several: s.waiting_on_several.mean() / on,
                        overtime: s.overtime.mean(),
                        overtime_on_duty: s.overtime_units.mean() / capacity,
                        changeovers: s.changeovers,
                        not_times: s.not_times,
                        changeover: s.setup_time
                            / (capacity * self.spec.experiment.run_length.as_secs_f64() * on),
                    }
                })
                .collect(),
            conveyors: self
                .conveyors
                .iter()
                .map(|c| ConveyorResult {
                    mean_parts: c.parts.mean(),
                    max_parts: c.parts.max(),
                    full: c.full.mean(),
                    entered: c.entered,
                    time: c.time.clone(),
                    time_by_type: c.time_by_type.clone(),
                    times: c.times.clone(),
                    within_target: c.within_target,
                    gave_up: c.gave_up,
                    within_target_by_type: c.within_target_by_type.clone(),
                    gave_up_by_type: c.gave_up_by_type.clone(),
                    empty: c.empty.mean(),
                    pickup_wait: c.pickup_wait.clone(),
                    requeued: c.requeued.clone(),
                    not_times: c.not_times,
                })
                .collect(),
            resources: self
                .resources
                .iter()
                .zip(&self.spec.resources)
                .map(|(r, spec)| {
                    // With a capacity by time of day, off shift is the share
                    // of units off duty, so busy is of the units on duty.
                    let off_shift = match spec.capacity_by_time {
                        Some(_) => r.off.mean() / f64::from(spec.capacity),
                        None => r.off.mean(),
                    };
                    ResourceResult {
                        // Of the time it's on shift (all the time without a schedule).
                        busy: r.busy.mean() / f64::from(spec.capacity) / working_share(off_shift),
                        walking: r.walking.mean()
                            / f64::from(spec.capacity)
                            / working_share(off_shift),
                        walked: r.walked,
                        off_shift,
                        overtime: r.overtime.mean(),
                        overtime_on_duty: r.overtime_units.mean() / f64::from(spec.capacity),
                    }
                })
                .collect(),
            sinks: self
                .sink_exited
                .iter()
                .zip(&self.sink_times)
                .zip(&self.sink_by_type)
                .zip(&self.sink_spent)
                .map(|(((&exited, times), by_type), spent)| SinkResult {
                    exited,
                    time_in_system: times.clone(),
                    by_type: by_type
                        .iter()
                        .map(|(exited, times)| TypeResult {
                            exited: *exited,
                            time_in_system: times.clone(),
                        })
                        .collect(),
                    value_added: spent[0].clone(),
                    other_processing: spent[1].clone(),
                    travel: spent[2].clone(),
                    cost: [
                        spent[3].clone(),
                        spent[4].clone(),
                        spent[5].clone(),
                        spent[6].clone(),
                    ],
                })
                .collect(),
            lines: self
                .lines
                .iter()
                .map(|l| LineResult {
                    moves: l.moves,
                    stops: l.stops,
                    stopped: l.stopped.mean() / working_share(1.0 - l.on.mean()),
                    stopped_by: l.stopped_by.clone(),
                })
                .collect(),
            vehicles: self
                .fleets
                .iter()
                .map(|f| {
                    let n = f.vehicles.len().max(1) as f64;
                    // Shares of the time on shift (all of it without a schedule).
                    // Breaks count as off shift.
                    let off_shift = f.off.mean() + f.on_break.mean() / n;
                    let on = working_share(off_shift);
                    FleetResult {
                        busy: f.busy.mean() / n / on,
                        empty: f.empty.mean() / n / on,
                        failed: f.failed.mean() / n / on,
                        off_shift,
                        trips: f.trips,
                        delivered: f.delivered,
                        failures: f.failure_count,
                    }
                })
                .collect(),
            measures: {
                let mut measures = self.measuring.results(
                    &self
                        .servers
                        .iter()
                        .map(|s| s.parts.mean())
                        .collect::<Vec<_>>(),
                    &self
                        .conveyors
                        .iter()
                        .map(|c| c.parts.mean())
                        .collect::<Vec<_>>(),
                );
                for ((i, t), path) in self.tracks.iter().zip(&self.track_paths) {
                    measures[*i].over_time = t.result(self.now);
                    measures[*i].path = path.means(self.now);
                }
                measures
            },
            variables: self
                .variable_averages
                .iter()
                .zip(&self.variable_paths)
                .map(|(v, path)| VariableResult {
                    path: path.means(self.now),
                    ..v.result(self.now)
                })
                .collect(),
            totals: Totals {
                in_system: in_system as u64,
                ..self.totals.clone()
            },
            charged_to_parts: self.charged,
        }
    }
}
