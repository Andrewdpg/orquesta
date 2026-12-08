//! The progress per node of the approved plan and its pure transitions (review 11, step 7). It lives in
//! `state.json` (the store saves it): there are no loose marks and no reconciliation on load. A done node
//! keeps the fingerprint of the declaration that left it done; re-approving compares against it.

use crate::combination;
use crate::combination::Combination;
use orquesta_core::{Discard, Discardable};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NodeState {
    #[default]
    Pending,
    Running,
    Done,
    Failed,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct DagNode {
    #[serde(default)]
    pub state: NodeState,
    /// The fingerprint, with its dependencies, of the declaration that left the node done. Only
    /// [`DagState::meet`] sets it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fingerprint: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<orquesta_core::Text>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct DagState {
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub nodes: BTreeMap<String, DagNode>,
    /// Steps that have finished writing but do not yet have the baselines green, in the order they
    /// finished.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pending_baselines: Vec<String>,
    /// Dependents of the step that asked for a growth that writes: they are not dispatched until the
    /// person approves the proposal.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub retained: BTreeSet<String>,
    /// The gate whose approval the job is waiting for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wait: Option<String>,
}

impl DagState {
    /// The progress a run starts with: a node that was left running (the process crashed) or that failed
    /// is retried. What is done stays done: only re-approving undoes it.
    pub fn on_resume(mut self, c: &Combination) -> Self {
        for p in c.steps() {
            let n = self.nodes.entry(p.name.clone()).or_default();
            if matches!(n.state, NodeState::Running | NodeState::Failed) {
                n.state = NodeState::Pending;
                n.reason = None;
            }
        }
        let nodes = &self.nodes;
        self.retained.retain(|n| nodes.contains_key(n));
        self.pending_baselines
            .retain(|n| nodes.get(n).map(|x| x.state) == Some(NodeState::Done));
        let mut seen = BTreeSet::new();
        self.pending_baselines.retain(|n| seen.insert(n.clone()));
        self
    }

    /// The gate whose approval the job is waiting for.
    pub fn wait(&self) -> Option<&str> {
        self.wait.as_deref()
    }

    pub fn done(&self, name: &str) -> bool {
        self.nodes.get(name).map(|n| n.state) == Some(NodeState::Done)
    }

    /// Leaves `name` done, with the fingerprint of its declaration in `c`.
    pub fn meet(&mut self, c: &Combination, name: &str) {
        let fingerprint = fingerprints_with_dependencies(c).get(name).copied();
        let n = self.nodes.entry(name.to_string()).or_default();
        n.state = NodeState::Done;
        n.fingerprint = fingerprint;
        n.reason = None;
    }

    /// Re-approving `new`: a node stays done if the fingerprint of its declaration (with that of its
    /// dependencies) is the same one it was left done with. The rest goes back to pending. Returns the
    /// steps that stay done.
    pub fn reapprove(&mut self, new: &Combination) -> BTreeSet<String> {
        let h = fingerprints_with_dependencies(new);
        let current: BTreeSet<String> = self
            .nodes
            .iter()
            .filter(|(name, n)| {
                n.state == NodeState::Done
                    && n.fingerprint.is_some()
                    && n.fingerprint == h.get(*name).copied()
            })
            .map(|(name, _)| name.clone())
            .collect();
        self.nodes.retain(|n, _| current.contains(n));
        self.pending_baselines.retain(|n| current.contains(n));
        self.retained.retain(|n| current.contains(n));
        self.wait = None;
        current
    }

    /// The step the job is at: the gate it is waiting for, or else the first one, in plan order, that is
    /// not done. With everything done, the length of the plan.
    pub fn cursor(&self, c: &Combination) -> usize {
        let steps = c.steps();
        self.wait
            .as_ref()
            .and_then(|e| steps.iter().position(|p| &p.name == e))
            .or_else(|| steps.iter().position(|p| !self.done(&p.name)))
            .unwrap_or(steps.len())
    }
}

pub fn keep_only_retained(c: &Combination, state: &DagState) -> bool {
    c.steps().iter().all(|p| {
        state.nodes.get(&p.name).map(|n| n.state) == Some(NodeState::Done)
            || state.retained.contains(&p.name)
    })
}

/// Pending nodes whose dependencies are already done, that are not in flight, and that do not wait for
/// the decision on a question from any of their dependencies.
pub fn ready_nodes(
    c: &Combination,
    graph: &crate::dag::Graph,
    state: &DagState,
    active: &BTreeSet<usize>,
    with_questions: &BTreeSet<String>,
) -> Vec<usize> {
    c.steps()
        .iter()
        .enumerate()
        .filter_map(|(i, p)| {
            if state.nodes.get(&p.name).map(|n| n.state) == Some(NodeState::Done)
                || active.contains(&i)
                || state.retained.contains(&p.name)
            {
                return None;
            }
            let deps = graph.dependencies.get(&p.name)?;
            let wait = waits_for_questions(&p.name);
            deps.iter()
                .all(|d| {
                    state.nodes.get(d).map(|n| n.state) == Some(NodeState::Done)
                        && !(wait && with_questions.contains(d))
                })
                .then_some(i)
        })
        .collect()
}

/// A step that finds things out only reads: it does not wait for the other questions of the step that
/// requested it.
pub fn waits_for_questions(step: &str) -> bool {
    !step.starts_with("discover-q-")
}

pub fn all_done(c: &Combination, state: &DagState) -> bool {
    c.steps()
        .iter()
        .all(|p| state.nodes.get(&p.name).map(|n| n.state) == Some(NodeState::Done))
}

/// The fingerprint does not include `depends_on`: dependencies come in through
/// `fingerprints_with_dependencies`, already resolved from the graph. If they came in raw, passing a
/// chain to the equivalent DAG (what `grow` does when a later step has already started) would change
/// the fingerprint of the steps already done, re-approval would erase their marks, and the job would
/// run again from the author.
pub fn step_fingerprint(p: &combination::Step) -> u64 {
    let mut without_deps = combination::StepData::clone(p);
    without_deps.depends_on = None;
    raw_fingerprint(&without_deps)
}

/// The fingerprint of a declaration as it is, with `depends_on` included.
pub fn raw_fingerprint(p: &combination::StepData) -> u64 {
    orquesta_core::fnv_bytes(
        serde_json::to_string(p)
            .discard(Discard::Accessory)
            .unwrap_or_default()
            .as_bytes(),
    )
}

/// The fingerprint of each step includes that of the steps it depends on: if a dependency changes,
/// what depends on it changes too, even if its own declaration is the same.
pub fn fingerprints_with_dependencies(c: &Combination) -> BTreeMap<String, u64> {
    let graph = c.graph();
    let decls: BTreeMap<&str, &combination::Step> =
        c.steps().iter().map(|p| (p.name.as_str(), p)).collect();
    let mut memo = BTreeMap::new();
    let mut stack = BTreeSet::new();
    for p in c.steps() {
        fingerprint_with_deps(&p.name, &decls, &graph.dependencies, &mut memo, &mut stack);
    }
    memo
}

fn fingerprint_with_deps(
    name: &str,
    decls: &BTreeMap<&str, &combination::Step>,
    deps: &BTreeMap<String, Vec<String>>,
    memo: &mut BTreeMap<String, u64>,
    stack: &mut BTreeSet<String>,
) -> u64 {
    if let Some(h) = memo.get(name) {
        return *h;
    }
    let mut text = decls
        .get(name)
        .map(|p| step_fingerprint(p).to_string())
        .unwrap_or_default();
    if stack.insert(name.to_string()) {
        for d in deps.get(name).cloned().unwrap_or_default() {
            text.push('\0');
            text.push_str(&d);
            text.push(':');
            if decls.contains_key(d.as_str()) {
                text.push_str(&fingerprint_with_deps(&d, decls, deps, memo, stack).to_string());
            } else {
                text.push_str(&orquesta_core::fnv_bytes(d.as_bytes()).to_string());
            }
        }
        stack.remove(name);
    }
    let h = orquesta_core::fnv_bytes(text.as_bytes());
    memo.insert(name.to_string(), h);
    h
}

#[cfg(test)]
mod tests {
    use super::*;

    /// a → b → c, with `a` done.
    fn chain() -> (Combination, crate::dag::Graph, DagState) {
        let c = crate::combination::read_for_test(
            std::path::Path::new("."),
            "steps:\n  - {name: a, harness: claude, model: m, session: new, task: t, writes: [.orquesta-a/], depends_on: []}\n  - {name: b, harness: claude, model: m, session: new, task: t, writes: [.orquesta-b/], depends_on: [a]}\n  - {name: c, harness: claude, model: m, session: new, task: t, writes: [.orquesta-c/], depends_on: [b]}\n",
        )
        .unwrap();
        let graph = crate::dag::build(&c);
        let mut state = DagState::default();
        for p in c.steps() {
            state.nodes.entry(p.name.clone()).or_default();
        }
        state.nodes.get_mut("a").unwrap().state = NodeState::Done;
        (c, graph, state)
    }

    #[test]
    fn answer_while_running_frees_in_same_run() {
        let (c, graph, state) = chain();
        let active = BTreeSet::new();
        let with_questions = BTreeSet::from(["a".to_string()]);
        assert!(ready_nodes(&c, &graph, &state, &active, &with_questions).is_empty());
        assert_eq!(
            ready_nodes(&c, &graph, &state, &active, &BTreeSet::new()),
            vec![1]
        );
    }

    #[test]
    fn step_that_finds_out_does_not_wait_for_requester_questions() {
        let c = crate::combination::read_for_test(
            std::path::Path::new("."),
            "steps:\n  - {name: a, harness: claude, model: m, session: new, task: t, writes: [.orquesta-a/], depends_on: []}\n  - {name: discover-q-1, harness: claude, model: m, session: new, task: t, writes: [.orquesta-av/], depends_on: [a]}\n  - {name: b, harness: claude, model: m, session: new, task: t, writes: [.orquesta-b/], depends_on: [a]}\n",
        )
        .unwrap();
        let graph = crate::dag::build(&c);
        let mut state = DagState::default();
        for p in c.steps() {
            state.nodes.entry(p.name.clone()).or_default();
        }
        state.nodes.get_mut("a").unwrap().state = NodeState::Done;
        let with_questions = BTreeSet::from(["a".to_string()]);
        assert_eq!(
            ready_nodes(&c, &graph, &state, &BTreeSet::new(), &with_questions),
            vec![1]
        );
    }

    #[test]
    fn question_of_a_step_no_longer_present_is_not_retained() {
        let (c, graph, state) = chain();
        let with_questions = BTreeSet::from(["inexistente".to_string()]);
        assert_eq!(
            ready_nodes(&c, &graph, &state, &BTreeSet::new(), &with_questions),
            vec![1]
        );
    }
}
