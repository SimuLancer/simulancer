//! Formulas over a part's attributes: `now + uniform(2 h, 6 h)`,
//! `rework + 1`, `rework >= 2 and type == frame`.
//!
//! Deliberately small: numbers and times (with units, or a time of day like
//! `08:30`), attribute names, `now`, `time_of_day`, `weekday` (1 for Monday
//! to 7, or `mon` ... `sun`), the date's `day_of_month`, `month` and
//! `days_in_month` (with `experiment.starts_on`), distributions (a random draw), `+ - * /`,
//! comparisons, `and`, `or`, `not`, `type == <part type>`, and the functions
//! `if`, `min`, `max`, `floor` and `mod`. Units are checked: a time can't be
//! added to a plain number. Plain numbers are always plain numbers here; the
//! model's default units don't apply.

use std::cell::RefCell;
use std::ops::Range;
use std::sync::Arc;

use simulancer_engine::spec::{BinaryOp, CalendarField, Expr, LookupKey, Place, Reading};

use crate::diagnostic::Span;
use crate::expr::{is_distribution, parse_number_distribution, parse_time_distribution};
use crate::units::{DefaultUnits, Dimension, parse_quantity};

/// What a formula gives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Time,
    Number,
    /// A condition: true or false.
    Truth,
}

impl Kind {
    pub fn describe(self) -> &'static str {
        match self {
            Kind::Time => "a time",
            Kind::Number => "a plain number",
            Kind::Truth => "a condition",
        }
    }
}

/// The names a formula can use.
pub struct Names<'a> {
    /// Attributes, in [`simulancer_engine::Spec`] order, with their kind.
    pub attributes: &'a [(&'a str, Kind)],
    /// Part types, for `type == <name>`.
    pub entities: &'a [&'a str],
    /// The model's variables, in [`simulancer_engine::Spec`] order: plain numbers.
    pub variables: &'a [&'a str],
    /// The model's tables, read as `table.column`.
    pub tables: &'a [Table],
    /// Servers, connections and resources whose state formulas read, as
    /// `name.parts`, `name.busy` and the like.
    pub objects: &'a [(&'a str, Object)],
    /// What the model's formulas read of the objects' state, in the order
    /// first read: `Expr::Reading(variables.len() + i)` is the `i`th.
    pub readings: &'a RefCell<Vec<Reading>>,
    /// The run's first date, in days from 1970-01-01 (`experiment.starts_on`),
    /// for `day_of_month`, `month` and `days_in_month`.
    pub first_day: Option<i64>,
}

/// An object whose state formulas read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Object {
    /// Index into [`simulancer_engine::Spec::servers`].
    Server(usize),
    /// A conveyor, queue or transport: index into
    /// [`simulancer_engine::Spec::conveyors`].
    Connection(usize),
    /// Index into [`simulancer_engine::Spec::resources`].
    Resource(usize),
}

impl Object {
    /// What formulas read of it, with what each gives.
    fn properties(self) -> &'static [(&'static str, Kind)] {
        use Kind::{Number, Truth};
        match self {
            Object::Server(_) => &[
                ("parts", Number),
                ("busy", Number),
                ("free", Number),
                ("capacity", Number),
                ("down", Truth),
            ],
            Object::Connection(_) => &[("parts", Number)],
            Object::Resource(_) => &[("busy", Number), ("free", Number), ("capacity", Number)],
        }
    }

    fn reading(self, property: &str) -> Reading {
        match (self, property) {
            (Object::Server(s), "parts") => Reading::Parts(Place::Server(s)),
            (Object::Server(s), "busy") => Reading::Busy(s),
            (Object::Server(s), "free") => Reading::Free(s),
            (Object::Server(s), "capacity") => Reading::Capacity(s),
            (Object::Server(s), _) => Reading::Down(s),
            (Object::Connection(c), _) => Reading::Parts(Place::Conveyor(c)),
            (Object::Resource(r), "busy") => Reading::ResourceBusy(r),
            (Object::Resource(r), "free") => Reading::ResourceFree(r),
            (Object::Resource(r), _) => Reading::ResourceCapacity(r),
        }
    }

    fn describe(self) -> &'static str {
        match self {
            Object::Server(_) => "server",
            Object::Connection(_) => "connection",
            Object::Resource(_) => "resource",
        }
    }
}

/// A table formulas look things up in (`tables:`), read from its file.
#[derive(Debug, Clone)]
pub struct Table {
    pub name: String,
    pub key: LookupKey,
    /// Each column's name, what it holds, and its value for each part type
    /// (with [`LookupKey::Type`]) or each key.
    pub columns: Vec<(String, Kind, Arc<[f64]>)>,
    /// By part type: the part types it has no row for.
    pub missing: Vec<String>,
}

const TIME_UNITS: &[&str] = &["ms", "s", "min", "h", "d"];
const LENGTH_UNITS: &[&str] = &["mm", "cm", "m", "km"];
const WORDS: &[&str] = &[
    "now",
    "type",
    "and",
    "or",
    "not",
    "time_of_day",
    "weekday",
    "day_of_month",
    "month",
    "days_in_month",
];
/// What formulas read of the date: they need `experiment.starts_on`.
const DATE_WORDS: &[(&str, CalendarField)] = &[
    ("day_of_month", CalendarField::DayOfMonth),
    ("month", CalendarField::Month),
    ("days_in_month", CalendarField::DaysInMonth),
];
/// Functions, written `name(a, b)`. (`min` is also a unit.)
const FUNCTIONS: &[&str] = &["if", "min", "max", "floor", "mod"];
/// The days of the week, as `weekday` gives them: Monday is 1. Time 0 is
/// Monday 00:00, as for schedules.
const DAYS: &[&str] = &["mon", "tue", "wed", "thu", "fri", "sat", "sun"];
const DAY: f64 = 86_400.0;

/// Words added since models could already use them as names of their own: a
/// model's attribute or variable with one of these names keeps its meaning,
/// and the word is only read where the model has no such name. (Before a
/// parenthesis, a distribution or a function is always itself.) Every word
/// added from now on goes here, so no release takes a name away from a model;
/// a test keeps the list of reserved words as it is.
const NOT_RESERVED: &[&str] = &["pert", "beta", "day_of_month", "month", "days_in_month"];

/// Why `name` can't be an attribute's name, if it can't: formulas would
/// read it as something else.
pub fn reserved(name: &str) -> Option<String> {
    if name.contains('-') {
        return Some(format!(
            "`{name}` can't be an attribute's name: `-` means minus in formulas (use `_`)"
        ));
    }
    let word = WORDS.contains(&name)
        || FUNCTIONS.contains(&name)
        || DAYS.contains(&name)
        || TIME_UNITS.contains(&name)
        || LENGTH_UNITS.contains(&name)
        || is_distribution(name);
    let taken = word && !NOT_RESERVED.contains(&name);
    taken.then(|| format!("`{name}` can't be an attribute's name: formulas use that word"))
}

/// Whether `text` reads like a formula rather than a distribution: it
/// adds, multiplies or divides, or names something only formulas know (an
/// attribute, a variable, a table, an object, `now`, a function...).
pub fn looks_like_formula(text: &str, names: &Names) -> bool {
    // One distribution, written out: whatever is in its parentheses (a
    // file's path, say) is its own.
    let text = text.trim();
    if let Some(open) = text.find('(')
        && is_distribution(text[..open].trim())
        && closing_paren(text, open) == Some(text.len() - 1)
    {
        return false;
    }
    if text.contains(['+', '*', '/']) {
        return true;
    }
    text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .filter(|w| !w.is_empty())
        .any(|w| {
            WORDS.contains(&w)
                || (FUNCTIONS.contains(&w) && w != "min")
                || names.attributes.iter().any(|(n, _)| *n == w)
                || names.variables.contains(&w)
                || names.tables.iter().any(|t| t.name == w)
                || names.objects.iter().any(|(n, _)| *n == w)
        })
}

/// Where the parenthesis opened at `open` closes.
fn closing_paren(text: &str, open: usize) -> Option<usize> {
    let mut depth = 0usize;
    for (i, c) in text[open..].char_indices() {
        match c {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    return Some(open + i);
                }
            }
            _ => {}
        }
    }
    None
}

/// The deepest parentheses, functions, `not` and minus signs go inside each
/// other, and the most terms a formula has. Parsing and working out a formula
/// both go as deep as it does, so with no limit a hostile one overflows the
/// stack, which ends the whole process (#373).
const DEEPEST: usize = 64;
const MOST_TERMS: usize = 1_000;

/// What's wrong with a formula, and which part of it, when it isn't all of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Wrong {
    pub message: String,
    /// Counted from the formula's first character that isn't a space.
    pub span: Option<Span>,
}

impl Wrong {
    /// The bytes `at` of `text` are wrong.
    fn at(message: String, text: &str, at: Range<usize>) -> Wrong {
        let start = text.len() - text.trim_start().len();
        let wrong = text[at.clone()].trim_end();
        let span = (!wrong.is_empty()).then(|| Span {
            start: text[start..at.start].chars().count() as u64,
            len: wrong.chars().count() as u64,
        });
        Wrong { message, span }
    }

    /// The first `word` in `text` is wrong.
    pub fn word(message: String, text: &str, word: &str) -> Wrong {
        let part_of_word = |c: char| c.is_alphanumeric() || c == '_';
        let found = text.match_indices(word).find(|(i, _)| {
            !text[..*i].ends_with(part_of_word) && !text[i + word.len()..].starts_with(part_of_word)
        });
        match found {
            Some((i, _)) => Wrong::at(message, text, i..i + word.len()),
            None => message.into(),
        }
    }

    /// The same part, with the message put in other words.
    pub fn explained(self, words: impl FnOnce(&str) -> String) -> Wrong {
        Wrong {
            message: words(&self.message),
            span: self.span,
        }
    }
}

impl From<String> for Wrong {
    fn from(message: String) -> Wrong {
        Wrong {
            message,
            span: None,
        }
    }
}

/// Parses a formula and tells what it gives.
pub fn parse(text: &str, names: &Names) -> Result<(Expr, Kind), Wrong> {
    let mut p = Parser {
        text,
        pos: 0,
        names,
        depth: 0,
        terms: 0,
    };
    let result = p.or()?;
    p.skip_space();
    if p.pos < text.len() {
        let message = format!("unexpected `{}` in `{text}`", text[p.pos..].trim_end());
        return Err(p.wrong(p.pos..text.len(), message));
    }
    Ok(result)
}

struct Parser<'a> {
    text: &'a str,
    pos: usize,
    names: &'a Names<'a>,
    /// How deep the cursor is, up to [`DEEPEST`].
    depth: usize,
    /// Terms read so far, up to [`MOST_TERMS`].
    terms: usize,
}

impl Parser<'_> {
    /// Reads something inside a parenthesis, a function, a `not` or a minus.
    fn inside<T>(&mut self, read: impl FnOnce(&mut Self) -> Result<T, Wrong>) -> Result<T, Wrong> {
        if self.depth == DEEPEST {
            return Err(format!(
                "the formula `{}` goes more than {DEEPEST} levels deep in parentheses, functions, `not` or minus signs",
                self.beginning()
            )
            .into());
        }
        self.depth += 1;
        let result = read(self);
        self.depth -= 1;
        result
    }

    /// Counts one more term.
    fn term(&mut self) -> Result<(), Wrong> {
        self.terms += 1;
        if self.terms > MOST_TERMS {
            return Err(format!(
                "the formula `{}` has more than {MOST_TERMS} terms",
                self.beginning()
            )
            .into());
        }
        Ok(())
    }

    /// The formula's first characters, to name one too long to repeat.
    fn beginning(&self) -> String {
        const SHOWN: usize = 40;
        let whole = self.whole();
        match whole.char_indices().nth(SHOWN) {
            Some((end, _)) => format!("{}...", &whole[..end]),
            None => whole.to_string(),
        }
    }

    fn wrong(&self, at: Range<usize>, message: String) -> Wrong {
        Wrong::at(message, self.text, at)
    }

    /// Where what comes next starts.
    fn next(&mut self) -> usize {
        self.skip_space();
        self.pos
    }

    fn rest(&self) -> &str {
        &self.text[self.pos..]
    }

    fn skip_space(&mut self) {
        let rest = self.rest();
        self.pos += rest.len() - rest.trim_start().len();
    }

    /// Consumes `symbol` if it comes next.
    fn eat(&mut self, symbol: &str) -> bool {
        self.skip_space();
        if self.rest().starts_with(symbol) {
            self.pos += symbol.len();
            true
        } else {
            false
        }
    }

    /// The word (letters, digits, `_`) at the cursor, without consuming it.
    fn peek_word(&mut self) -> &str {
        self.skip_space();
        let rest = self.rest();
        let starts = rest.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_');
        let end = if starts {
            rest.find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
                .unwrap_or(rest.len())
        } else {
            0
        };
        &rest[..end]
    }

    fn eat_word(&mut self, word: &str) -> bool {
        if self.peek_word() == word {
            self.pos += word.len();
            true
        } else {
            false
        }
    }

    fn whole(&self) -> &str {
        self.text.trim()
    }

    fn or(&mut self) -> Result<(Expr, Kind), Wrong> {
        let start = self.next();
        let mut left = self.and()?;
        while self.eat_word("or") {
            let (word, end) = (self.pos - 2, self.next());
            let right = self.and()?;
            left = self.logic(
                BinaryOp::Or,
                "or",
                (left, start..word),
                (right, end..self.pos),
            )?;
        }
        Ok(left)
    }

    fn and(&mut self) -> Result<(Expr, Kind), Wrong> {
        let start = self.next();
        let mut left = self.not()?;
        while self.eat_word("and") {
            let (word, end) = (self.pos - 3, self.next());
            let right = self.not()?;
            left = self.logic(
                BinaryOp::And,
                "and",
                (left, start..word),
                (right, end..self.pos),
            )?;
        }
        Ok(left)
    }

    fn logic(
        &self,
        op: BinaryOp,
        word: &str,
        ((a, ka), a_at): ((Expr, Kind), Range<usize>),
        ((b, kb), b_at): ((Expr, Kind), Range<usize>),
    ) -> Result<(Expr, Kind), Wrong> {
        for (k, at) in [(ka, a_at), (kb, b_at)] {
            if k != Kind::Truth {
                return Err(self.wrong(
                    at,
                    format!(
                        "`{word}` joins conditions, but one side is {} in `{}`",
                        k.describe(),
                        self.whole()
                    ),
                ));
            }
        }
        Ok((Expr::Binary(op, Box::new(a), Box::new(b)), Kind::Truth))
    }

    fn not(&mut self) -> Result<(Expr, Kind), Wrong> {
        if self.eat_word("not") {
            let start = self.next();
            let (x, k) = self.inside(Self::not)?;
            if k != Kind::Truth {
                return Err(self.wrong(
                    start..self.pos,
                    format!(
                        "`not` takes a condition, not {} in `{}`",
                        k.describe(),
                        self.whole()
                    ),
                ));
            }
            return Ok((Expr::Not(Box::new(x)), Kind::Truth));
        }
        self.comparison()
    }

    fn comparison(&mut self) -> Result<(Expr, Kind), Wrong> {
        if self.eat_word("type") {
            return self.type_test();
        }
        let start = self.next();
        let (a, ka) = self.sum()?;
        const OPS: &[(&str, BinaryOp)] = &[
            ("<=", BinaryOp::Le),
            (">=", BinaryOp::Ge),
            ("==", BinaryOp::Eq),
            ("!=", BinaryOp::Ne),
            ("<", BinaryOp::Lt),
            (">", BinaryOp::Gt),
        ];
        let Some(&(symbol, op)) = OPS.iter().find(|(s, _)| self.eat(s)) else {
            return Ok((a, ka));
        };
        let (b, kb) = self.sum()?;
        if ka != kb {
            return Err(self.wrong(
                start..self.pos,
                format!(
                    "`{symbol}` compares {} with {} in `{}`",
                    ka.describe(),
                    kb.describe(),
                    self.whole()
                ),
            ));
        }
        Ok((Expr::Binary(op, Box::new(a), Box::new(b)), Kind::Truth))
    }

    /// After `type`: `== <part type>` or `!= <part type>`.
    fn type_test(&mut self) -> Result<(Expr, Kind), Wrong> {
        self.term()?;
        let start = self.pos - "type".len();
        let equal = if self.eat("==") {
            true
        } else if self.eat("!=") {
            false
        } else {
            return Err(self.wrong(
                start..self.pos,
                format!(
                    "write `type == <part type>` or `type != <part type>` in `{}`",
                    self.whole()
                ),
            ));
        };
        self.skip_space();
        let rest = self.rest();
        let end = rest
            .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '-'))
            .unwrap_or(rest.len());
        let name = &rest[..end];
        let Some(entity) = self.names.entities.iter().position(|e| *e == name) else {
            return Err(self.wrong(
                self.pos..self.pos + end,
                format!(
                    "`{name}` isn't a part type (part types: {})",
                    self.names.entities.join(", ")
                ),
            ));
        };
        self.pos += end;
        let test = Expr::IsType(entity);
        let test = if equal {
            test
        } else {
            Expr::Not(Box::new(test))
        };
        Ok((test, Kind::Truth))
    }

    fn sum(&mut self) -> Result<(Expr, Kind), Wrong> {
        let start = self.next();
        let mut left = self.product()?;
        loop {
            let (op, verb) = if self.eat("+") {
                (BinaryOp::Add, "add")
            } else if self.eat("-") {
                (BinaryOp::Sub, "subtract")
            } else {
                return Ok(left);
            };
            let right = self.product()?;
            let (ka, kb) = (left.1, right.1);
            if ka != kb || ka == Kind::Truth {
                return Err(self.wrong(
                    start..self.pos,
                    format!(
                        "can't {verb} {} and {} in `{}`",
                        ka.describe(),
                        kb.describe(),
                        self.whole()
                    ),
                ));
            }
            left = (Expr::Binary(op, Box::new(left.0), Box::new(right.0)), ka);
        }
    }

    fn product(&mut self) -> Result<(Expr, Kind), Wrong> {
        use Kind::{Number, Time};
        let start = self.next();
        let mut left = self.unary()?;
        loop {
            let (op, verb) = if self.eat("*") {
                (BinaryOp::Mul, "multiply")
            } else if self.eat("/") {
                (BinaryOp::Div, "divide")
            } else {
                return Ok(left);
            };
            let right = self.unary()?;
            let kind = match (op, left.1, right.1) {
                (BinaryOp::Mul, Time, Number) | (BinaryOp::Mul, Number, Time) => Some(Time),
                (BinaryOp::Div, Time, Number) => Some(Time),
                (BinaryOp::Div, Time, Time) => Some(Number),
                (_, Number, Number) => Some(Number),
                _ => None,
            };
            let Some(kind) = kind else {
                return Err(self.wrong(
                    start..self.pos,
                    format!(
                        "can't {verb} {} by {} in `{}`",
                        left.1.describe(),
                        right.1.describe(),
                        self.whole()
                    ),
                ));
            };
            left = (Expr::Binary(op, Box::new(left.0), Box::new(right.0)), kind);
        }
    }

    fn unary(&mut self) -> Result<(Expr, Kind), Wrong> {
        if self.eat("-") {
            let start = self.next();
            let (x, k) = self.inside(Self::unary)?;
            if k == Kind::Truth {
                return Err(self.wrong(
                    start..self.pos,
                    format!("can't negate a condition in `{}`", self.whole()),
                ));
            }
            return Ok((Expr::Neg(Box::new(x)), k));
        }
        self.atom()
    }

    fn atom(&mut self) -> Result<(Expr, Kind), Wrong> {
        self.term()?;
        if self.eat("(") {
            let open = self.pos - 1;
            let inner = self.inside(Self::or)?;
            if !self.eat(")") {
                return Err(
                    self.wrong(open..open + 1, format!("missing `)` in `{}`", self.whole()))
                );
            }
            return Ok(inner);
        }
        self.skip_space();
        if self
            .rest()
            .starts_with(|c: char| c.is_ascii_digit() || c == '.')
        {
            return self.number();
        }
        let word = self.peek_word().to_string();
        if word.is_empty() {
            return Err(match self.rest().chars().next() {
                // What it ends with is what needs something after it.
                None => {
                    let text = self.text.trim_end();
                    let last = text
                        .trim_end_matches(|c: char| c.is_ascii_alphanumeric() || c == '_')
                        .len();
                    let symbol = text.chars().next_back().map_or(0, char::len_utf8);
                    self.wrong(
                        last.min(text.len() - symbol)..text.len(),
                        format!("`{}` ends too early", self.whole()),
                    )
                }
                Some(c) => self.wrong(
                    self.pos..self.pos + c.len_utf8(),
                    format!("unexpected `{c}` in `{}`", self.whole()),
                ),
            });
        }
        let at = self.pos..self.pos + word.len();
        self.pos = at.end;
        if self.rest().trim_start().starts_with('(') && is_distribution(&word) {
            return self.draw(&word);
        }
        if self.rest().trim_start().starts_with('(') && FUNCTIONS.contains(&word.as_str()) {
            return self.call(&word);
        }
        if word == "now" {
            return Ok((Expr::Now, Kind::Time));
        }
        if word == "time_of_day" {
            return Ok((time_of_day(), Kind::Time));
        }
        if word == "weekday" {
            // floor(mod(now, 7 d) / 1 d) + 1
            let day = Expr::Binary(
                BinaryOp::Div,
                Box::new(Expr::Binary(
                    BinaryOp::Mod,
                    Box::new(Expr::Now),
                    Box::new(Expr::Seconds(7.0 * DAY)),
                )),
                Box::new(Expr::Seconds(DAY)),
            );
            let weekday = Expr::Binary(
                BinaryOp::Add,
                Box::new(Expr::Floor(Box::new(day))),
                Box::new(Expr::Value(1.0)),
            );
            return Ok((weekday, Kind::Number));
        }
        // The model's own names come before these (see `NOT_RESERVED`), and
        // with a dot after it, it's an object or a table.
        let own = self.rest().starts_with('.')
            || self.names.attributes.iter().any(|(n, _)| *n == word)
            || self.names.variables.contains(&word.as_str());
        if !own && let Some(&(_, field)) = DATE_WORDS.iter().find(|(w, _)| *w == word) {
            let Some(first_day) = self.names.first_day else {
                return Err(self.wrong(at, format!(
                    "`{word}` in `{}` needs a date for the run to start on: `experiment: {{ starts_on: 2027-03-01 }}` (a Monday)",
                    self.whole()
                )));
            };
            return Ok((Expr::Calendar { field, first_day }, Kind::Number));
        }
        if let Some(i) = DAYS.iter().position(|d| *d == word) {
            return Ok((Expr::Value(i as f64 + 1.0), Kind::Number));
        }
        if let Some(table) = self.names.tables.iter().find(|t| t.name == word) {
            return self.lookup(table);
        }
        if let Some(i) = self.names.attributes.iter().position(|(n, _)| *n == word) {
            return Ok((Expr::Attribute(i), self.names.attributes[i].1));
        }
        if let Some(i) = self.names.variables.iter().position(|n| *n == word) {
            return Ok((Expr::Variable(i), Kind::Number));
        }
        if let Some(&(_, object)) = self.names.objects.iter().find(|(n, _)| *n == word) {
            return self.read_object(&word, object);
        }
        if self.rest().starts_with('.') {
            return Err(self.wrong(at, self.no_such_object(&word)));
        }
        let known: Vec<String> = self
            .names
            .attributes
            .iter()
            .map(|(n, _)| format!("`{n}`"))
            .chain(self.names.variables.iter().map(|n| format!("`{n}`")))
            .collect();
        if FUNCTIONS.contains(&word.as_str()) {
            return Err(self.wrong(
                at,
                format!(
                    "`{word}` in `{}` is a function: write `{word}(...)`",
                    self.whole()
                ),
            ));
        }
        Err(self.wrong(at, format!(
            "`{word}` in `{}` isn't {} ({}: {}), `now`, `time_of_day`, `weekday` or a distribution",
            self.whole(),
            if self.names.variables.is_empty() {
                "an attribute"
            } else {
                "an attribute or a variable"
            },
            if self.names.variables.is_empty() {
                "attributes"
            } else {
                "attributes and variables"
            },
            if known.is_empty() {
                "none".into()
            } else {
                known.join(", ")
            }
        )))
    }

    /// After an object's name: `.property`, what it reads of its state.
    fn read_object(&mut self, word: &str, object: Object) -> Result<(Expr, Kind), Wrong> {
        let start = self.pos - word.len();
        let properties = object.properties();
        let listed = || {
            properties
                .iter()
                .map(|(p, _)| format!("`{word}.{p}`"))
                .collect::<Vec<_>>()
                .join(", ")
        };
        if !self.rest().starts_with('.') {
            return Err(self.wrong(
                start..self.pos,
                format!(
                    "`{word}` in `{}` is a {}: read its state as {}",
                    self.whole(),
                    object.describe(),
                    listed()
                ),
            ));
        }
        self.pos += 1;
        let property = self.peek_word().to_string();
        let Some(&(_, kind)) = properties.iter().find(|(p, _)| *p == property) else {
            return Err(self.wrong(
                start..self.pos + property.len(),
                format!(
                    "{} `{word}` has no `{property}` in `{}`: formulas read {}",
                    object.describe(),
                    self.whole(),
                    listed()
                ),
            ));
        };
        self.pos += property.len();
        let reading = object.reading(&property);
        let mut readings = self.names.readings.borrow_mut();
        let i = readings
            .iter()
            .position(|r| *r == reading)
            .unwrap_or_else(|| {
                readings.push(reading);
                readings.len() - 1
            });
        Ok((Expr::Reading(self.names.variables.len() + i), kind))
    }

    /// `word.something` where `word` isn't an object a formula can read.
    fn no_such_object(&self, word: &str) -> String {
        let names: Vec<&str> = self.names.objects.iter().map(|(n, _)| *n).collect();
        let hint = crate::messages::did_you_mean(word, &names)
            .map(|c| format!(": did you mean `{c}`?"))
            .unwrap_or_else(|| {
                if names.is_empty() {
                    String::new()
                } else {
                    let known: Vec<String> = names.iter().map(|n| format!("`{n}`")).collect();
                    format!(
                        " (servers, connections and resources: {})",
                        known.join(", ")
                    )
                }
            });
        format!(
            "no server, connection or resource is called `{word}` in `{}`{hint}",
            self.whole()
        )
    }

    /// After a table's name: `.column`, the column's value for the part.
    fn lookup(&mut self, table: &Table) -> Result<(Expr, Kind), Wrong> {
        let start = self.pos - table.name.len();
        let columns = || {
            table
                .columns
                .iter()
                .map(|(c, _, _)| format!("`{c}`"))
                .collect::<Vec<_>>()
                .join(", ")
        };
        if !self.rest().starts_with('.') {
            return Err(self.wrong(
                start..self.pos,
                format!(
                    "`{}` is a table: name a column, like `{}.{}`, in `{}`",
                    table.name,
                    table.name,
                    table.columns.first().map_or("column", |c| c.0.as_str()),
                    self.whole()
                ),
            ));
        }
        self.pos += 1;
        let column = self.peek_word().to_string();
        let Some((_, kind, values)) = table.columns.iter().find(|(c, _, _)| *c == column) else {
            return Err(self.wrong(
                start..self.pos + column.len(),
                format!(
                    "table `{}` has no column `{column}` (columns: {})",
                    table.name,
                    columns()
                ),
            ));
        };
        if !table.missing.is_empty() {
            return Err(self.wrong(start..self.pos + column.len(), format!(
                "table `{}` has no row for part type{} {}: every part type needs one for a formula to look it up",
                table.name,
                if table.missing.len() == 1 { "" } else { "s" },
                table.missing.join(", ")
            )));
        }
        self.pos += column.len();
        Ok((
            Expr::Lookup {
                name: format!("{}.{column}", table.name).into(),
                key: table.key.clone(),
                values: values.clone(),
            },
            *kind,
        ))
    }

    /// `name(a, b, ...)`: one of [`FUNCTIONS`].
    fn call(&mut self, name: &str) -> Result<(Expr, Kind), Wrong> {
        let start = self.pos - name.len();
        self.eat("(");
        let open = self.pos;
        let mut args = Vec::new();
        // Where each one is.
        let mut at = Vec::new();
        loop {
            let from = self.next();
            args.push(self.inside(Self::or)?);
            at.push(from..self.pos);
            if !self.eat(",") {
                break;
            }
        }
        if !self.eat(")") {
            return Err(self.wrong(
                start..open,
                format!("missing `)` after `{name}(` in `{}`", self.whole()),
            ));
        }
        let wanted = match name {
            "if" => 3,
            "floor" => 1,
            _ => 2,
        };
        if args.len() != wanted {
            let how = match name {
                "if" => "`if(condition, value, otherwise)`",
                "floor" => "`floor(number)`",
                "mod" => "`mod(value, divisor)`",
                "min" => "`min(a, b)`",
                _ => "`max(a, b)`",
            };
            return Err(self.wrong(
                start..self.pos,
                format!(
                    "`{name}` takes {wanted} value{}, as {how}, in `{}`",
                    if wanted == 1 { "" } else { "s" },
                    self.whole()
                ),
            ));
        }
        let mut args = args.into_iter();
        let mut next = || args.next().expect("counted");
        match name {
            "if" => {
                let (c, kc) = next();
                let (a, ka) = next();
                let (b, kb) = next();
                if kc != Kind::Truth {
                    return Err(self.wrong(
                        at[0].clone(),
                        format!(
                            "`if` starts with a condition, not {} in `{}`",
                            kc.describe(),
                            self.whole()
                        ),
                    ));
                }
                if ka != kb {
                    return Err(self.wrong(
                        at[1].start..at[2].end,
                        format!(
                            "`if` gives {} or {}: both must be the same kind in `{}`",
                            ka.describe(),
                            kb.describe(),
                            self.whole()
                        ),
                    ));
                }
                Ok((Expr::If(Box::new(c), Box::new(a), Box::new(b)), ka))
            }
            "floor" => {
                let (x, k) = next();
                if k != Kind::Number {
                    return Err(self.wrong(at[0].clone(), format!(
                        "`floor` takes a plain number, not {}, in `{}`: divide a time by one first, like `floor(now / 1 d)`",
                        k.describe(),
                        self.whole()
                    )));
                }
                Ok((Expr::Floor(Box::new(x)), Kind::Number))
            }
            _ => {
                let op = match name {
                    "mod" => BinaryOp::Mod,
                    "min" => BinaryOp::Min,
                    _ => BinaryOp::Max,
                };
                let (a, ka) = next();
                let (b, kb) = next();
                if ka != kb || ka == Kind::Truth {
                    return Err(self.wrong(
                        at[0].start..at[1].end,
                        format!(
                            "`{name}` takes two times or two plain numbers, not {} and {}, in `{}`",
                            ka.describe(),
                            kb.describe(),
                            self.whole()
                        ),
                    ));
                }
                Ok((Expr::Binary(op, Box::new(a), Box::new(b)), ka))
            }
        }
    }

    /// A number, with a time unit if one follows, or a time of day (`08:30`).
    fn number(&mut self) -> Result<(Expr, Kind), Wrong> {
        if let Some(clock) = self.clock()? {
            return Ok(clock);
        }
        let start = self.pos;
        let rest = self.rest();
        let mut end = rest
            .find(|c: char| !(c.is_ascii_digit() || c == '.'))
            .unwrap_or(rest.len());
        // An exponent: `1e3`, `2.5E-4`.
        let exp = &rest[end..];
        if let Some(after) = exp.strip_prefix(['e', 'E']) {
            let sign = usize::from(after.starts_with(['+', '-']));
            if after[sign..].starts_with(|c: char| c.is_ascii_digit()) {
                let digits = after[sign..]
                    .find(|c: char| !c.is_ascii_digit())
                    .unwrap_or(after.len() - sign);
                end += 1 + sign + digits;
            }
        }
        let literal = rest[..end].to_string();
        let Ok(value) = literal.parse::<f64>() else {
            return Err(self.wrong(
                start..start + end,
                format!("`{literal}` isn't a number in `{}`", self.whole()),
            ));
        };
        self.pos += end;
        let save = self.pos;
        let unit = self.peek_word().to_string();
        if TIME_UNITS.contains(&unit.as_str()) {
            self.pos += unit.len();
            let seconds = parse_quantity(
                &format!("{literal} {unit}"),
                Dimension::Time,
                &DefaultUnits::default(),
            )
            .map_err(|message| self.wrong(start..self.pos, message))?;
            return Ok((Expr::Seconds(seconds), Kind::Time));
        }
        if LENGTH_UNITS.contains(&unit.as_str()) {
            return Err(self.wrong(
                start..self.pos + unit.len(),
                format!(
                    "formulas use times and plain numbers, not lengths like `{literal} {unit}`"
                ),
            ));
        }
        self.pos = save;
        Ok((Expr::Value(value), Kind::Number))
    }

    /// A time of day, `HH:MM`, as the time since midnight.
    fn clock(&mut self) -> Result<Option<(Expr, Kind)>, Wrong> {
        let rest = self.rest();
        let hours_end = rest
            .find(|c: char| !c.is_ascii_digit())
            .unwrap_or(rest.len());
        let Some(after) = rest[hours_end..].strip_prefix(':') else {
            return Ok(None);
        };
        let minutes_end = after
            .find(|c: char| !c.is_ascii_digit())
            .unwrap_or(after.len());
        let text = &rest[..hours_end + 1 + minutes_end];
        let (hours, minutes) = (&rest[..hours_end], &after[..minutes_end]);
        let bad = || {
            let message = format!(
                "`{text}` isn't a time of day (write `HH:MM`, from `00:00` to `24:00`) in `{}`",
                self.whole()
            );
            self.wrong(self.pos..self.pos + text.len(), message)
        };
        if hours.is_empty() || hours.len() > 2 || minutes.len() != 2 {
            return Err(bad());
        }
        let (h, m): (u32, u32) = (
            hours.parse().map_err(|_| bad())?,
            minutes.parse().map_err(|_| bad())?,
        );
        if m >= 60 || h > 24 || (h == 24 && m > 0) {
            return Err(bad());
        }
        self.pos += text.len();
        Ok(Some((
            Expr::Seconds(f64::from(h * 3600 + m * 60)),
            Kind::Time,
        )))
    }

    /// `name(...)`: a random draw of times (if its arguments have units) or
    /// of plain numbers.
    fn draw(&mut self, name: &str) -> Result<(Expr, Kind), Wrong> {
        let word = self.pos - name.len();
        self.eat("(");
        let start = self.pos;
        let close = self.rest().find(')').ok_or_else(|| {
            let message = format!("missing `)` after `{name}(` in `{}`", self.whole());
            self.wrong(word..start, message)
        })?;
        let inner = &self.text[start..start + close];
        self.pos = start + close + 1;
        let text = format!("{name}({inner})");
        // `discrete` has the value before the colon; the others, after it.
        let value_side = |arg: &'_ str| -> String {
            match arg.split_once(':') {
                Some((k, _)) if name == "discrete" => k.trim().to_string(),
                Some((_, v)) => v.trim().to_string(),
                None => arg.trim().to_string(),
            }
        };
        let wrong = |message| self.wrong(word..self.pos, message);
        let has_units = inner
            .split(',')
            .map(value_side)
            .any(|v| v.contains(char::is_whitespace));
        if has_units {
            let distribution =
                parse_time_distribution(&text, &DefaultUnits::default()).map_err(wrong)?;
            Ok((
                Expr::Draw {
                    distribution,
                    time: true,
                },
                Kind::Time,
            ))
        } else {
            let distribution = parse_number_distribution(&text).map_err(wrong)?;
            Ok((
                Expr::Draw {
                    distribution,
                    time: false,
                },
                Kind::Number,
            ))
        }
    }
}

/// The time since midnight: `mod(now, 1 d)`.
fn time_of_day() -> Expr {
    Expr::Binary(
        BinaryOp::Mod,
        Box::new(Expr::Now),
        Box::new(Expr::Seconds(DAY)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use simulancer_engine::spec::Distribution;

    const ATTRIBUTES: &[(&str, Kind)] = &[("due", Kind::Time), ("rework", Kind::Number)];
    const OBJECTS: &[(&str, Object)] = &[
        ("mill", Object::Server(0)),
        ("buffer", Object::Connection(2)),
        ("crew", Object::Resource(1)),
    ];

    fn with_names<T>(f: impl FnOnce(&Names) -> T) -> T {
        let readings = RefCell::new(Vec::new());
        f(&Names {
            attributes: ATTRIBUTES,
            entities: &["frame", "wheel-set"],
            variables: &["open"],
            tables: &[],
            objects: OBJECTS,
            readings: &readings,
            first_day: None,
        })
    }

    fn parse_it(text: &str) -> Result<(Expr, Kind), String> {
        with_names(|names| parse(text, names)).map_err(|wrong| wrong.message)
    }

    fn kind(text: &str) -> Kind {
        parse_it(text).unwrap_or_else(|e| panic!("{text}: {e}")).1
    }

    fn error(text: &str) -> String {
        parse_it(text).unwrap_err()
    }

    /// A stack overflow ends the process, so these must be errors (#373).
    #[test]
    fn hostile_formulas_are_errors() {
        let n = 200_000;
        with_names(|names| {
            for (text, error) in [
                ("(".repeat(n) + "1" + &")".repeat(n), "levels deep"),
                ("-".repeat(n) + "1", "levels deep"),
                ("not ".repeat(n) + "(rework > 1)", "levels deep"),
                ("floor(".repeat(n) + "1" + &")".repeat(n), "levels deep"),
                ("rework + ".repeat(n) + "1", "more than 1000 terms"),
                ("rework * ".repeat(n) + "1", "more than 1000 terms"),
                (
                    "type == frame or ".repeat(n) + "type == frame",
                    "more than 1000 terms",
                ),
            ] {
                let message = parse(&text, names).unwrap_err().message;
                assert!(message.contains(error), "{message}");
                assert!(message.len() < 300, "a short message: {}", message.len());
            }
            // What fits is worked out as ever.
            let deep = "(".repeat(64) + "1" + &")".repeat(64);
            assert_eq!(parse(&deep, names).unwrap().0, Expr::Value(1.0));
            assert!(parse(&("rework + ".repeat(999) + "1"), names).is_ok());
        });
    }

    #[test]
    fn kinds_follow_units() {
        assert_eq!(kind("now + uniform(2 h, 6 h)"), Kind::Time);
        assert_eq!(kind("rework + 1"), Kind::Number);
        assert_eq!(kind("(due - now) / 1 h"), Kind::Number);
        assert_eq!(kind("2 * 30 min"), Kind::Time);
        assert_eq!(kind("uniform(1, 10)"), Kind::Number);
        assert_eq!(kind("-rework"), Kind::Number);
        assert_eq!(kind("1.5e3"), Kind::Number);
        assert_eq!(
            kind("rework >= 2 and not (due < now or type == wheel-set)"),
            Kind::Truth
        );
        assert_eq!(kind("type != frame"), Kind::Truth);
    }

    #[test]
    fn values_are_in_seconds() {
        let (expr, _) = parse_it("now + 2 h").unwrap();
        assert_eq!(
            expr,
            Expr::Binary(
                BinaryOp::Add,
                Box::new(Expr::Now),
                Box::new(Expr::Seconds(7200.0))
            )
        );
        let (expr, _) = parse_it("exponential(mean: 5)").unwrap();
        assert_eq!(
            expr,
            Expr::Draw {
                distribution: Distribution::Exponential { mean: 5.0 },
                time: false
            }
        );
    }

    #[test]
    fn precedence() {
        let (expr, _) = parse_it("1 + 2 * rework").unwrap();
        assert_eq!(
            expr,
            Expr::Binary(
                BinaryOp::Add,
                Box::new(Expr::Value(1.0)),
                Box::new(Expr::Binary(
                    BinaryOp::Mul,
                    Box::new(Expr::Value(2.0)),
                    Box::new(Expr::Attribute(1))
                ))
            )
        );
    }

    #[test]
    fn errors() {
        let cases = [
            ("due + 1", "can't add a time and a plain number"),
            ("rework * due * due", "can't multiply a time by a time"),
            ("rework / due", "can't divide a plain number by a time"),
            ("due < 3", "compares a time with a plain number"),
            ("rework and due", "`and` joins conditions"),
            ("not rework", "`not` takes a condition"),
            ("type == bike", "`bike` isn't a part type"),
            ("type frame", "write `type == <part type>`"),
            (
                "priority + 1",
                "`priority` in `priority + 1` isn't an attribute",
            ),
            ("3 m", "not lengths"),
            ("uniform(2 h, 1 h)", "`min` < `max`"),
            ("uniform(1 h, 2)", "has no unit"),
            ("(rework + 1", "missing `)`"),
            ("rework +", "ends too early"),
            ("rework 2", "unexpected `2`"),
        ];
        for (text, expected) in cases {
            let err = error(text);
            assert!(err.contains(expected), "{text}: {err}");
        }
    }

    #[test]
    fn errors_say_which_part_is_wrong() {
        // The part between the brackets.
        let cases = [
            "[now + rework * 2]",
            "2 * (  [due + 1]  ) ",
            "rework > 0 and [rework]",
            "[rework] or due < now",
            "not [rework]",
            "rework > 0 and [due < 3] and rework < 3",
            "[rework * due * due]",
            "1 + [rework / due]",
            "rework >= 1 and type == [bike]",
            "[type] frame",
            "  1 + [priority]",
            "now + [3 m]",
            "now + [uniform(2 h, 1 h)] + 1 h",
            "now + [uniform(]2 h, 6 h",
            "[(]rework + 1",
            "1 + [max(]1, 2",
            "rework [+]",
            "rework > 1 [and] ",
            "rework [2]",
            "rework + [&] 2",
            "time_of_day > [08:60]",
            "if([rework], 1, 2)",
            "if(rework > 1, [1 h, 2])",
            "1 + [if(rework > 1, 1 h)]",
            "floor([now])",
            "max([due, 1])",
            "[max] + 1",
            "[mill] + 1",
            "1 + [buffer.busy]",
            "[mil].parts",
            "[mill.down + 1]",
            "[day_of_month] <= 5",
            "[1.2.3] + rework",
        ];
        for case in cases {
            let text = case.replace(['[', ']'], "");
            let wrong = with_names(|names| parse(&text, names)).unwrap_err();
            let span = wrong.span.unwrap_or_else(|| panic!("{case}: no part"));
            let (start, end) = (span.start as usize, (span.start + span.len) as usize);
            let shown: String = text.trim().chars().collect::<Vec<_>>()[start..end]
                .iter()
                .collect();
            let expected = &case[case.find('[').unwrap() + 1..case.find(']').unwrap()];
            assert_eq!(shown, expected, "{case}: {}", wrong.message);
            assert_eq!(start, case.trim().find('[').unwrap(), "{case}");
        }
        // Counted in characters, and nothing to mark when it's all of it.
        let wrong = with_names(|names| parse("rework > 1 é", names)).unwrap_err();
        assert_eq!(wrong.span, Some(Span { start: 11, len: 1 }));
        assert_eq!(Wrong::from(String::new()).span, None);
        let word = Wrong::word(String::new(), " know + now", "now");
        assert_eq!(word.span, Some(Span { start: 7, len: 3 }));
    }

    #[test]
    fn the_clock_and_functions() {
        assert_eq!(
            kind("time_of_day >= 08:00 and time_of_day < 20:30"),
            Kind::Truth
        );
        assert_eq!(kind("weekday >= sat"), Kind::Truth);
        assert_eq!(kind("if(rework > 1, 2 h, 30 min)"), Kind::Time);
        assert_eq!(kind("if(type == frame, rework, 0) + 1"), Kind::Number);
        assert_eq!(kind("max(0 s, due - now)"), Kind::Time);
        assert_eq!(kind("min(rework, 3)"), Kind::Number);
        assert_eq!(kind("floor(now / 1 d)"), Kind::Number);
        assert_eq!(kind("mod(now, 8 h)"), Kind::Time);
        // `min` after a number is still minutes.
        assert_eq!(kind("5 min + min(due, 1 h)"), Kind::Time);
        let (expr, _) = parse_it("24:00 - 08:30").unwrap();
        assert_eq!(
            expr,
            Expr::Binary(
                BinaryOp::Sub,
                Box::new(Expr::Seconds(86_400.0)),
                Box::new(Expr::Seconds(30_600.0))
            )
        );
        let (expr, _) = parse_it("sun").unwrap();
        assert_eq!(expr, Expr::Value(7.0));
    }

    #[test]
    fn clock_and_function_errors() {
        let cases = [
            ("time_of_day > 25:00", "isn't a time of day"),
            ("time_of_day > 8:5", "isn't a time of day"),
            ("time_of_day > 08:60", "isn't a time of day"),
            ("time_of_day > 8", "compares a time with a plain number"),
            ("if(rework, 1, 2)", "`if` starts with a condition"),
            ("if(rework > 1, 1 h, 2)", "both must be the same kind"),
            ("if(rework > 1, 1 h)", "`if` takes 3 values"),
            ("floor(now)", "`floor` takes a plain number"),
            ("max(due, 1)", "two times or two plain numbers"),
            ("mod(rework > 1, 2)", "two times or two plain numbers"),
            ("max + 1", "is a function"),
            ("max(1, 2", "missing `)`"),
        ];
        for (text, expected) in cases {
            let err = error(text);
            assert!(err.contains(expected), "{text}: {err}");
        }
    }

    #[test]
    fn objects_state() {
        assert_eq!(kind("buffer.parts >= 6 and not mill.down"), Kind::Truth);
        assert_eq!(kind("mill.free + crew.free"), Kind::Number);
        assert_eq!(kind("mill.capacity - mill.busy"), Kind::Number);
        // Each reading is numbered after the variables, once.
        let (expr, _) = with_names(|names| {
            let parsed = parse("mill.busy + crew.busy + mill.busy", names);
            assert_eq!(
                *names.readings.borrow(),
                [Reading::Busy(0), Reading::ResourceBusy(1)]
            );
            parsed
        })
        .unwrap();
        assert!(expr.any(&mut |x| *x == Expr::Reading(2)));
        let cases = [
            ("mill + 1", "is a server: read its state as `mill.parts`"),
            ("buffer.busy", "connection `buffer` has no `busy`"),
            ("crew.parts", "formulas read `crew.busy`, `crew.free`"),
            ("mil.parts", "did you mean `mill`?"),
            ("mill.down + 1", "can't add a condition"),
        ];
        for (text, expected) in cases {
            let err = error(text);
            assert!(err.contains(expected), "{text}: {err}");
        }
    }

    #[test]
    fn the_date() {
        let err = error("day_of_month <= 5");
        assert!(err.contains("needs a date for the run"), "{err}");
        let readings = RefCell::new(Vec::new());
        // 2027-03-01, a Monday.
        let first = simulancer_engine::spec::days_from_civil(2027, 3, 1);
        let names = Names {
            attributes: ATTRIBUTES,
            entities: &[],
            variables: &[],
            tables: &[],
            objects: &[],
            readings: &readings,
            first_day: Some(first),
        };
        let (expr, kind) =
            parse("day_of_month > days_in_month - 3 or month == 12", &names).unwrap();
        assert_eq!(kind, Kind::Truth);
        assert!(expr.any(&mut |x| matches!(
            x,
            Expr::Calendar {
                field: CalendarField::DaysInMonth,
                first_day
            } if *first_day == first
        )));
    }

    #[test]
    fn reserved_names() {
        assert!(reserved("weekday").is_some());
        assert!(reserved("sat").is_some());
        assert!(reserved("max").is_some());

        assert!(reserved("due").is_none());
        assert!(reserved("now").is_some());
        assert!(reserved("min").is_some());
        assert!(reserved("uniform").is_some());
        assert!(reserved("order-size").is_some());

        // The whole list, frozen: a word that isn't here goes in
        // `NOT_RESERVED`, or models that use it as a name stop loading.
        let words = [WORDS, FUNCTIONS, DAYS, TIME_UNITS, LENGTH_UNITS].concat();
        let mut taken: Vec<&str> = words
            .into_iter()
            .chain(crate::expr::distributions())
            .filter(|w| reserved(w).is_some())
            .collect();
        taken.sort();
        taken.dedup();
        assert_eq!(
            taken.join(" "),
            "and cm constant d discrete empirical exponential floor fri gamma h if km lognormal \
             m max min mm mod mon ms normal not now or s sat sun thu time_of_day triangular tue \
             type uniform wed weekday weibull"
        );

        // An attribute can have a newer distribution's name.
        assert!(reserved("beta").is_none());
        let readings = RefCell::new(Vec::new());
        let names = Names {
            attributes: &[("beta", Kind::Number)],
            entities: &[],
            variables: &[],
            tables: &[],
            objects: &[],
            readings: &readings,
            first_day: None,
        };
        let (expr, _) = parse("beta + beta(2, 5, 0, 1)", &names).unwrap();
        assert!(expr.any(&mut |x| *x == Expr::Attribute(0)));
        assert!(expr.any(&mut |x| matches!(x, Expr::Draw { .. })));
    }
}
