//! How parts choose among outputs, and servers among inputs.

use serde_saphyr::Spanned;
use simulancer_engine::spec::{Expr, InputRule, Routing};

use crate::formula::{self, Kind as FormulaKind};
use crate::raw::{self, Scalar};

use super::times::draws;
use super::{Builder, Scope};

/// The ways out of a source or server, for the rule that chooses among them.
struct Ways<'a> {
    scope: &'a Scope<'a>,
    name: &'a Spanned<String>,
    outputs: &'a [usize],
}

impl Ways<'_> {
    fn list(&self, items: &[usize]) -> String {
        listed(self.scope, items)
    }
}

/// Connections, for messages.
fn listed(scope: &Scope, items: &[usize]) -> String {
    items
        .iter()
        .map(|&c| format!("`{}`", scope.connections[c]))
        .collect::<Vec<_>>()
        .join(", ")
}

impl Builder<'_> {
    /// The outgoing conveyors of a source or server and how parts choose
    /// among them. A rule is required with two or more.
    pub(super) fn output_rule(
        &mut self,
        scope: &Scope,
        name: &Spanned<String>,
        kind: &str,
        rule: &Option<Spanned<raw::RawOutputRule>>,
        outputs: &[usize],
    ) -> Option<(Vec<usize>, Routing)> {
        if outputs.is_empty() {
            self.error(
                name,
                format!("{kind} `{}` has no outgoing conveyor", name.value),
            );
            return None;
        }
        let Some(rule) = rule else {
            if outputs.len() == 1 {
                return Some((outputs.to_vec(), Routing::Single));
            }
            self.error(
                name,
                format!(
                    "{kind} `{}` has {} outgoing conveyors ({}); add `output: {{ rule: probability | round_robin | first_available | shortest_queue | by_type | by_condition }}` to say how parts choose",
                    name.value,
                    outputs.len(),
                    listed(scope, outputs)
                ),
            );
            return None;
        };
        let rule = &rule.value;
        let routes_apply = matches!(
            rule.rule.value,
            raw::OutputRuleKind::ByType
                | raw::OutputRuleKind::ByCondition
                | raw::OutputRuleKind::FirstAvailable
                | raw::OutputRuleKind::ShortestQueue
        );
        if rule.routes.is_some() && !routes_apply {
            self.error(
                &rule.rule,
                "`routes` only apply to `rule: by_type`, `by_condition`, `first_available` and `shortest_queue`".to_string(),
            );
            return None;
        }
        let line = match &rule.count {
            None => false,
            Some(c) if rule.rule.value != raw::OutputRuleKind::ShortestQueue => {
                self.error(
                    c,
                    "`count` only applies to `rule: shortest_queue`".to_string(),
                );
                return None;
            }
            Some(c) => match c.value.as_str() {
                "connection" => false,
                "with_server" => true,
                _ => {
                    self.error(
                        c,
                        "`count` is `connection` (the parts on each route, the default) or `with_server` (also those at the server it leads to)".to_string(),
                    );
                    return None;
                }
            },
        };
        if rule.weights.is_some() && rule.rule.value != raw::OutputRuleKind::Probability {
            self.error(
                &rule.rule,
                "`weights` only apply to `rule: probability`".to_string(),
            );
            return None;
        }
        let ways = Ways {
            scope,
            name,
            outputs,
        };
        let routing = match rule.rule.value {
            raw::OutputRuleKind::ByCondition => {
                Routing::ByCondition(self.by_condition(&ways, rule)?)
            }
            raw::OutputRuleKind::ByType => Routing::ByType(self.by_type(&ways, rule)?),
            raw::OutputRuleKind::RoundRobin => Routing::RoundRobin,
            raw::OutputRuleKind::FirstAvailable | raw::OutputRuleKind::ShortestQueue
                if rule.routes.is_some() || line =>
            {
                Routing::Among {
                    routes: self.among(&ways, rule)?,
                    shortest: rule.rule.value == raw::OutputRuleKind::ShortestQueue,
                    line,
                }
            }
            raw::OutputRuleKind::FirstAvailable => Routing::FirstAvailable,
            raw::OutputRuleKind::ShortestQueue => Routing::ShortestQueue,
            raw::OutputRuleKind::Probability => Routing::Probability(self.weights(&ways, rule)?),
        };
        Some((outputs.to_vec(), routing))
    }

    /// The way out a rule names, or an error if it isn't one.
    fn outgoing(&mut self, ways: &Ways, conveyor: &Spanned<String>) -> Option<usize> {
        let found = ways
            .outputs
            .iter()
            .copied()
            .find(|&c| ways.scope.connections[c] == conveyor.value);
        if found.is_none() {
            self.error(
                conveyor,
                format!(
                    "`{}` isn't an outgoing conveyor of `{}` (those are {})",
                    conveyor.value,
                    ways.name.value,
                    ways.list(ways.outputs)
                ),
            );
        }
        found
    }

    /// `rule: by_condition`: the first route whose condition holds.
    fn by_condition(
        &mut self,
        ways: &Ways,
        rule: &raw::RawOutputRule,
    ) -> Option<Vec<(Option<Expr>, usize)>> {
        let routes = match rule.routes.as_ref().map(|r| (&r.value, r)) {
            Some((raw::RawRoutes::Conditions(routes), _)) if !routes.is_empty() => routes,
            Some((_, at)) => {
                self.error(
                    at,
                    "`rule: by_condition` takes a list of routes: `- { when: \"rework >= 2\", to: c_scrap }`, ending with `- { to: <conveyor> }` for every other part".to_string(),
                );
                return None;
            }
            None => {
                self.error(
                    &rule.rule,
                    format!(
                        "`rule: by_condition` needs `routes`: a list of `{{ when: <condition>, to: <conveyor> }}` (one of {}), ending with `{{ to: <conveyor> }}` for every other part",
                        ways.list(ways.outputs)
                    ),
                );
                return None;
            }
        };
        let mut found = Vec::new();
        let mut ok = true;
        for (i, route) in routes.iter().enumerate() {
            let last = i + 1 == routes.len();
            let to = self.outgoing(ways, &route.to);
            let when = match (&route.when, last) {
                (None, true) => Some(None),
                (None, false) => {
                    self.error(
                        &route.to,
                        "only the last route goes without `when`: a route without one takes every part, so those after it would never be used".to_string(),
                    );
                    None
                }
                (Some(when), true) => {
                    self.error(
                        when,
                        "the last route has no `when`: it takes every part the conditions before it don't, so none is left to chance".to_string(),
                    );
                    None
                }
                (Some(when), false) => {
                    let text = match &when.value {
                        Scalar::Number(n) => n.to_string(),
                        Scalar::Text(t) => t.clone(),
                    };
                    match formula::parse(&text, &ways.scope.names) {
                        Ok((expr, FormulaKind::Truth)) => Some(Some(expr)),
                        Ok((_, kind)) => {
                            self.error(
                                when,
                                format!(
                                    "`when` is a condition, like `rework >= 2`, but `{}` is {}",
                                    text.trim(),
                                    kind.describe()
                                ),
                            );
                            None
                        }
                        Err(wrong) => {
                            self.wrong_formula(when, wrong);
                            None
                        }
                    }
                }
            };
            match (when, to) {
                (Some(when), Some(to)) => found.push((when, to)),
                _ => ok = false,
            }
        }
        ok.then_some(found)
    }

    /// `rule: by_type`: a way out for each part type, `None` without a route.
    fn by_type(&mut self, ways: &Ways, rule: &raw::RawOutputRule) -> Option<Vec<Option<usize>>> {
        let routes = match rule.routes.as_ref().map(|r| (&r.value, r)) {
            Some((raw::RawRoutes::ByType(routes), _)) => Some(routes),
            Some((_, at)) => {
                self.error(
                    at,
                    "`rule: by_type` takes `routes` as part type -> conveyor, like `{ frame: c_paint }`".to_string(),
                );
                return None;
            }
            None => None,
        };
        let Some(routes) = routes else {
            self.error(
                &rule.rule,
                format!(
                    "`rule: by_type` needs `routes`: part type -> conveyor (one of {})",
                    ways.list(ways.outputs)
                ),
            );
            return None;
        };
        let mut found: Vec<Option<usize>> = vec![None; ways.scope.types.names.len()];
        let mut ok = true;
        let what = format!("`{}` routes", ways.name.value);
        for (part_type, conveyor) in &routes.0 {
            let e = self.part_type(part_type, &part_type.value, &ways.scope.types, &what);
            let c = self.outgoing(ways, conveyor);
            match (e, c) {
                (Some(e), Some(c)) => found[e] = Some(c),
                _ => ok = false,
            }
        }
        ok.then_some(found)
    }

    /// The routes `first_available` and `shortest_queue` choose among, each
    /// with the condition that opens it.
    fn among(
        &mut self,
        ways: &Ways,
        rule: &raw::RawOutputRule,
    ) -> Option<Vec<(Option<Expr>, usize)>> {
        match rule.routes.as_ref().map(|r| (&r.value, r)) {
            // `count: with_server` alone: every output, in order, open to all.
            None => Some(ways.outputs.iter().map(|&c| (None, c)).collect()),
            Some((raw::RawRoutes::Conditions(routes), at)) if !routes.is_empty() => {
                let mut found: Vec<(Option<Expr>, usize)> = Vec::new();
                let mut ok = true;
                for route in routes {
                    let Some(to) = self.outgoing(ways, &route.to) else {
                        ok = false;
                        continue;
                    };
                    if found.iter().any(|(_, c)| *c == to) {
                        self.error(&route.to, format!("`{}` is listed twice", route.to.value));
                        ok = false;
                        continue;
                    }
                    let when = match &route.when {
                        None => None,
                        Some(when) => {
                            let text = match &when.value {
                                Scalar::Number(n) => n.to_string(),
                                Scalar::Text(t) => t.clone(),
                            };
                            match formula::parse(&text, &ways.scope.names) {
                                Ok((expr, FormulaKind::Truth)) if !draws(&expr) => Some(expr),
                                Ok((_, FormulaKind::Truth)) => {
                                    self.error(when, "`when` here can't draw at random: it's checked again each time the part tries to leave".to_string());
                                    ok = false;
                                    continue;
                                }
                                Ok((_, kind)) => {
                                    self.error(
                                        when,
                                        format!(
                                            "`when` is a condition, like `items <= 10`, but `{}` is {}",
                                            text.trim(),
                                            kind.describe()
                                        ),
                                    );
                                    ok = false;
                                    continue;
                                }
                                Err(wrong) => {
                                    self.wrong_formula(when, wrong);
                                    ok = false;
                                    continue;
                                }
                            }
                        }
                    };
                    found.push((when, to));
                }
                if !ok {
                    return None;
                }
                let missing: Vec<usize> = ways
                    .outputs
                    .iter()
                    .copied()
                    .filter(|c| !found.iter().any(|(_, f)| f == c))
                    .collect();
                if !missing.is_empty() {
                    self.error(
                        at,
                        format!(
                            "every outgoing conveyor of `{}` is a route: add {}",
                            ways.name.value,
                            ways.list(&missing)
                        ),
                    );
                    return None;
                }
                if found.iter().all(|(w, _)| w.is_some()) {
                    self.error(
                        at,
                        "at least one route has no `when`, so every part has a way out".to_string(),
                    );
                    return None;
                }
                Some(found)
            }
            Some((_, at)) => {
                self.error(
                    at,
                    "`routes` here is a list of `{ to: <conveyor>, when: <condition> }`, the condition optional: the routes open to a part are those whose condition holds".to_string(),
                );
                None
            }
        }
    }

    /// `rule: probability`: the share of parts each way out takes.
    fn weights(&mut self, ways: &Ways, rule: &raw::RawOutputRule) -> Option<Vec<f64>> {
        let Some(weights) = &rule.weights else {
            self.error(
                &rule.rule,
                format!(
                    "`rule: probability` needs `weights` for {}",
                    ways.list(ways.outputs)
                ),
            );
            return None;
        };
        let mut found: Vec<Option<f64>> = vec![None; ways.outputs.len()];
        let mut ok = true;
        for (conveyor, weight) in &weights.0 {
            let Some(c) = self.outgoing(ways, conveyor) else {
                ok = false;
                continue;
            };
            if !(weight.value.is_finite() && weight.value.n > 0.0) {
                self.error(weight, "weights must be greater than zero".to_string());
                ok = false;
            }
            if let Some(k) = ways.outputs.iter().position(|&o| o == c) {
                found[k] = Some(weight.value.n);
            }
        }
        let missing: Vec<usize> = ways
            .outputs
            .iter()
            .zip(&found)
            .filter(|(_, w)| w.is_none())
            .map(|(&c, _)| c)
            .collect();
        if ok && !missing.is_empty() {
            self.error(
                &rule.rule,
                format!("`weights` has no entry for {}", ways.list(&missing)),
            );
            ok = false;
        }
        let weights: Vec<f64> = found.into_iter().map(|w| w.unwrap_or(0.0)).collect();
        let sum: f64 = weights.iter().sum();
        if ok && (sum - 1.0).abs() > 1e-6 {
            self.error(&rule.rule, format!("`weights` add up to {sum}, not 1"));
            ok = false;
        }
        ok.then_some(weights)
    }

    /// The incoming conveyors of a server, in the order its rule uses them.
    /// A rule is required with two or more.
    pub(super) fn input_rule(
        &mut self,
        scope: &Scope,
        name: &Spanned<String>,
        rule: &Option<Spanned<raw::RawInputRule>>,
        inputs: &[usize],
    ) -> Option<(Vec<usize>, InputRule)> {
        if inputs.is_empty() {
            self.error(
                name,
                format!("server `{}` has no incoming conveyor", name.value),
            );
            return None;
        }
        let Some(rule) = rule else {
            if inputs.len() == 1 {
                return Some((inputs.to_vec(), InputRule::Single));
            }
            self.error(
                name,
                format!(
                    "server `{}` has {} incoming conveyors ({}); add `input: {{ rule: first_come | priority | round_robin | lowest | highest }}` to say which part it takes next",
                    name.value,
                    inputs.len(),
                    listed(scope, inputs)
                ),
            );
            return None;
        };
        let rule = &rule.value;
        let by_attribute = matches!(
            rule.rule.value,
            raw::InputRuleKind::Lowest | raw::InputRuleKind::Highest
        );
        match (&rule.by, by_attribute) {
            (None, true) => {
                self.error(
                    &rule.rule,
                    "`lowest` and `highest` need `by: <attribute>`, the attribute they compare"
                        .to_string(),
                );
                return None;
            }
            (Some(by), false) => {
                self.error(
                    by,
                    "`by` only applies to `rule: lowest` and `rule: highest`".to_string(),
                );
                return None;
            }
            _ => {}
        }
        match (rule.rule.value, &rule.order) {
            (raw::InputRuleKind::Priority, None) => {
                self.error(
                    &rule.rule,
                    format!(
                        "`rule: priority` needs `order`, listing {} from highest priority to lowest",
                        listed(scope, inputs)
                    ),
                );
                None
            }
            (raw::InputRuleKind::Priority, Some(order)) => {
                let mut ordered = Vec::new();
                let mut ok = true;
                for conveyor in &order.value {
                    match inputs
                        .iter()
                        .find(|&&c| scope.connections[c] == conveyor.value)
                    {
                        None => {
                            self.error(
                                conveyor,
                                format!(
                                    "`{}` isn't an incoming conveyor of `{}` (those are {})",
                                    conveyor.value,
                                    name.value,
                                    listed(scope, inputs)
                                ),
                            );
                            ok = false;
                        }
                        Some(&c) if ordered.contains(&c) => {
                            self.error(conveyor, format!("`{}` is listed twice", conveyor.value));
                            ok = false;
                        }
                        Some(&c) => ordered.push(c),
                    }
                }
                let missing: Vec<usize> = inputs
                    .iter()
                    .copied()
                    .filter(|c| !ordered.contains(c))
                    .collect();
                if ok && !missing.is_empty() {
                    self.error(
                        order,
                        format!("`order` is missing {}", listed(scope, &missing)),
                    );
                    ok = false;
                }
                ok.then_some((ordered, InputRule::Priority))
            }
            (_, Some(order)) => {
                self.error(
                    order,
                    "`order` only applies to `rule: priority`".to_string(),
                );
                None
            }
            (raw::InputRuleKind::FirstCome, None) => Some((inputs.to_vec(), InputRule::FirstCome)),
            (kind @ (raw::InputRuleKind::Lowest | raw::InputRuleKind::Highest), None) => {
                let by = rule.by.as_ref().expect("checked above");
                let a = self.attribute(by, &scope.names)?;
                let rule = if kind == raw::InputRuleKind::Lowest {
                    InputRule::Lowest(a)
                } else {
                    InputRule::Highest(a)
                };
                Some((inputs.to_vec(), rule))
            }
            (raw::InputRuleKind::RoundRobin, None) => {
                Some((inputs.to_vec(), InputRule::RoundRobin))
            }
        }
    }
}
