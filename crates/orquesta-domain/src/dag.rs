//! Pure validation of a plan with dependencies.
//!
//! This module **does not run anything**: it turns a combination into a graph, computes the waves that
//! could run in parallel, and rejects the cases a parallel scheduler cannot make safe. The DAG scheduler
//! consumes this graph with a dynamic queue of ready nodes. All the pieces of a combination (including
//! instruments, mutation and experiments) run inside the DAG.
//!
//! Compatibility: without `depends_on` in any step, the plan is the usual linear chain. If any step
//! declares it, all of them must declare it (a root uses `depends_on: []`), so there is no doubt
//! between "no dependencies" and "explicit root".
//!

use crate::combination::{Combination, Session, StepView, without_dot};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Without `depends_on`: the list is a chain.
    Linear,
    /// With `depends_on`: the list is a topological view; the edges decide.
    Dag,
}

/// What makes a plan invalid. Each variant names the step and the data that fails.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, orquesta_macros::ErrorKind)]
#[kind(code = "domain.dag")]
pub enum Error {
    #[error("the combination has no steps")]
    #[es("la combinación no tiene pasos")]
    #[kind(Invalid)]
    WithoutSteps,
    #[error("step `{step}`: name is repeated")]
    #[es("paso `{step}`: nombre repetido")]
    #[kind(Invalid)]
    RepeatedName { step: String },
    #[error(
        "step `{step}`: in a plan with dependencies every step declares `depends_on` (use `depends_on: []` for a root)"
    )]
    #[es(
        "paso `{step}`: en un plan con dependencias todos los pasos declaran `depends_on` (usa `depends_on: []` para una raíz)"
    )]
    #[kind(Invalid)]
    MissingDependsOn { step: String },
    #[error("step `{step}`: cannot depend on itself")]
    #[es("paso `{step}`: no puede depender de sí mismo")]
    #[kind(Invalid)]
    DependsOnItself { step: String },
    #[error("step `{step}`: depends on `{depends}`, which does not exist")]
    #[es("paso `{step}`: depende de `{depends}`, que no existe")]
    #[kind(Invalid)]
    MissingDependency { step: String, depends: String },
    #[error("step `{step}`: `{depends}` is repeated in `depends_on`")]
    #[es("paso `{step}`: `{depends}` está repetido en `depends_on`")]
    #[kind(Invalid)]
    RepeatedDependency { step: String, depends: String },
    #[error("step `{step}`: `approves: {approved}` does not exist")]
    #[es("paso `{step}`: `approves: {approved}` no existe")]
    #[kind(Invalid)]
    MissingApproval { step: String, approved: String },
    #[error(
        "step `{step}`: `session: author` has no author step (new session, neither instrument nor divergence)"
    )]
    #[es(
        "paso `{step}`: `session: author` no tiene un paso autor (sesión nueva, no instrumento ni divergencia)"
    )]
    #[kind(Invalid)]
    WithoutAuthor { step: String },
    #[error("there is a cycle in the dependencies: {nodes}", nodes = .nodes.join(" → "))]
    #[es("hay un ciclo en las dependencias: {nodes}", nodes = .nodes.join(" → "))]
    #[kind(Invalid)]
    Cycle { nodes: Vec<String> },
    #[error(
        "steps `{a}` and `{b}`: they write overlapping paths and have no order; add `depends_on` or separate `writes`"
    )]
    #[es(
        "pasos `{a}` y `{b}`: escriben rutas que se solapan y no tienen orden; agrega `depends_on` o separa `writes`"
    )]
    #[kind(Invalid)]
    OverlappingWrites { a: String, b: String },
    #[error(
        "steps `{a}` and `{b}`: they resume the same author session and have no order; add `depends_on`"
    )]
    #[es(
        "pasos `{a}` y `{b}`: reanudan la misma sesión del autor y no tienen orden; agrega `depends_on`"
    )]
    #[kind(Invalid)]
    SharedSession { a: String, b: String },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Graph {
    pub mode: Mode,
    /// Effective dependencies, including the implicit ones from gates and from `session: author`.
    pub dependencies: BTreeMap<String, Vec<String>>,
    /// Topological layers. They are not execution barriers: they show what could run together.
    pub waves: Vec<Vec<String>>,
    pub errors: Vec<Error>,
}

impl Graph {
    pub fn empty() -> Graph {
        Graph {
            mode: Mode::Linear,
            dependencies: BTreeMap::new(),
            waves: vec![],
            errors: vec![],
        }
    }

    pub fn max_width(&self) -> usize {
        self.waves.iter().map(Vec::len).max().unwrap_or(0)
    }
}

/// A plan is a DAG if any step declares `depends_on`, even if the list is empty.
pub fn is_dag(c: &Combination) -> bool {
    is_dag_steps(c.steps())
}

/// Same as `is_dag`, for raw steps.
pub fn is_dag_steps<P: StepView>(steps: &[P]) -> bool {
    steps.iter().any(|p| p.depends_on().is_some())
}

pub fn build(c: &Combination) -> Graph {
    build_steps(c.steps())
}

/// Builds the graph of steps that are not validated yet; growth uses it to collect the errors
/// of the floor together with those of `read`.
pub fn build_steps<P: StepView>(steps: &[P]) -> Graph {
    let mut errors = Vec::new();
    if steps.is_empty() {
        errors.push(Error::WithoutSteps);
    }

    let mut index: HashMap<String, usize> = HashMap::new();
    for (i, p) in steps.iter().enumerate() {
        if index.insert(p.name().to_string(), i).is_some() {
            errors.push(Error::RepeatedName {
                step: p.name().to_string(),
            });
        }
    }

    if steps.is_empty() {
        return Graph {
            mode: Mode::Linear,
            dependencies: BTreeMap::new(),
            waves: vec![],
            errors,
        };
    }

    let mode = if is_dag_steps(steps) {
        Mode::Dag
    } else {
        Mode::Linear
    };
    if mode == Mode::Linear {
        return linear_graph(steps, errors);
    }

    // In DAG mode nothing is guessed: each step states its dependencies, even if they are [].
    let mut dependencies = declared_dependencies(steps, &index, &mut errors);
    add_approvals(steps, &index, &mut dependencies, &mut errors);
    add_author_dependency(steps, &mut dependencies, &mut errors);

    // Unique names are the real nodes; a duplicate does not invent a second node.
    let nodes: BTreeSet<String> = index.keys().cloned().collect();
    let waves = waves_by_dependencies(&nodes, &dependencies, &index, &mut errors);
    validate_overlaps_and_sessions(steps, &dependencies, &mut errors);

    Graph {
        mode,
        dependencies,
        waves,
        errors,
    }
}

/// Plan with no `depends_on` in any step: the usual linear chain.
fn linear_graph<P: StepView>(steps: &[P], errors: Vec<Error>) -> Graph {
    let mut dependencies = BTreeMap::new();
    let mut waves = Vec::with_capacity(steps.len());
    for (i, p) in steps.iter().enumerate() {
        let deps = if i == 0 {
            vec![]
        } else {
            vec![steps[i - 1].name().to_string()]
        };
        dependencies.insert(p.name().to_string(), deps);
        waves.push(vec![p.name().to_string()]);
    }
    Graph {
        mode: Mode::Linear,
        dependencies,
        waves,
        errors,
    }
}

/// Reads `depends_on` from each step and collects the errors in its shape.
fn declared_dependencies<P: StepView>(
    steps: &[P],
    index: &HashMap<String, usize>,
    errors: &mut Vec<Error>,
) -> BTreeMap<String, Vec<String>> {
    let mut dependencies: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for p in steps {
        let Some(list) = p.depends_on() else {
            errors.push(Error::MissingDependsOn {
                step: p.name().to_string(),
            });
            dependencies.insert(p.name().to_string(), vec![]);
            continue;
        };
        let mut deps = Vec::new();
        for d in list {
            if d == p.name() {
                errors.push(Error::DependsOnItself {
                    step: p.name().to_string(),
                });
            } else if !index.contains_key(d) {
                errors.push(Error::MissingDependency {
                    step: p.name().to_string(),
                    depends: d.clone(),
                });
            } else if deps.contains(d) {
                errors.push(Error::RepeatedDependency {
                    step: p.name().to_string(),
                    depends: d.clone(),
                });
            } else {
                deps.push(d.clone());
            }
        }
        dependencies.insert(p.name().to_string(), deps);
    }
    dependencies
}

/// A gate approves something: even if it does not repeat it, it depends on it.
fn add_approvals<P: StepView>(
    steps: &[P],
    index: &HashMap<String, usize>,
    dependencies: &mut BTreeMap<String, Vec<String>>,
    errors: &mut Vec<Error>,
) {
    for p in steps {
        let Some(approved) = p.approval_of() else {
            continue;
        };
        if !index.contains_key(approved) {
            errors.push(Error::MissingApproval {
                step: p.name().to_string(),
                approved: approved.to_string(),
            });
        } else if let Some(deps) = dependencies.get_mut(p.name())
            && !deps.iter().any(|d| d == approved)
        {
            deps.push(approved.to_string());
        }
    }
}

/// Steps that resume the author's session need the author to have finished first.
fn add_author_dependency<P: StepView>(
    steps: &[P],
    dependencies: &mut BTreeMap<String, Vec<String>>,
    errors: &mut Vec<Error>,
) {
    let author = steps
        .iter()
        .find(|p| p.is_author())
        .map(|p| p.name().to_string());
    for p in steps {
        if p.session() != Some(Session::Author) {
            continue;
        }
        match &author {
            Some(a) => {
                if let Some(deps) = dependencies.get_mut(p.name())
                    && !deps.contains(a)
                {
                    deps.push(a.clone());
                }
            }
            None => errors.push(Error::WithoutAuthor {
                step: p.name().to_string(),
            }),
        }
    }
}

/// Computes the waves by dependency level; if not all nodes come out, there is a cycle.
fn waves_by_dependencies(
    nodes: &BTreeSet<String>,
    dependencies: &BTreeMap<String, Vec<String>>,
    index: &HashMap<String, usize>,
    errors: &mut Vec<Error>,
) -> Vec<Vec<String>> {
    let mut pending: BTreeMap<String, usize> = nodes.iter().map(|n| (n.clone(), 0)).collect();
    let mut dependents: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (n, deps) in dependencies {
        if !nodes.contains(n) {
            continue;
        }
        for d in deps {
            if !nodes.contains(d) {
                continue;
            }
            if let Some(p) = pending.get_mut(n) {
                *p += 1;
            }
            dependents.entry(d.clone()).or_default().push(n.clone());
        }
    }

    let mut ready_nodes: Vec<String> = pending
        .iter()
        .filter(|(_, n)| **n == 0)
        .map(|(n, _)| n.clone())
        .collect();
    let mut levels: BTreeMap<String, usize> = BTreeMap::new();
    let mut processed = 0usize;
    while !ready_nodes.is_empty() {
        ready_nodes.sort_by_key(|n| index.get(n).copied().unwrap_or(usize::MAX));
        let n = ready_nodes.remove(0);
        let level = levels.get(&n).copied().unwrap_or(0);
        processed += 1;
        if let Some(ds) = dependents.get(&n) {
            for d in ds {
                let Some(p) = pending.get_mut(d) else {
                    continue;
                };
                *p = p.saturating_sub(1);
                let e = levels.entry(d.clone()).or_insert(0);
                *e = (*e).max(level + 1);
                if *p == 0 {
                    ready_nodes.push(d.clone());
                }
            }
        }
    }
    if processed < nodes.len() {
        let cycle: Vec<String> = nodes
            .iter()
            .filter(|n| pending.get(*n).copied().unwrap_or(0) > 0)
            .cloned()
            .collect();
        errors.push(Error::Cycle { nodes: cycle });
    }

    let mut by_level: BTreeMap<usize, Vec<String>> = BTreeMap::new();
    for n in nodes {
        by_level
            .entry(levels.get(n).copied().unwrap_or(0))
            .or_default()
            .push(n.clone());
    }
    let mut waves = Vec::new();
    for (_, mut layer) in by_level {
        layer.sort_by_key(|n| index.get(n).copied().unwrap_or(usize::MAX));
        waves.push(layer);
    }
    waves
}

/// Rejects the pairs that can run together and write the same thing, and author steps without order.
fn validate_overlaps_and_sessions<P: StepView>(
    steps: &[P],
    dependencies: &BTreeMap<String, Vec<String>>,
    errors: &mut Vec<Error>,
) {
    // Two steps that can run together cannot write the same thing. If the plan wants to do
    // it, it must declare the order; the list alone is no longer enough.
    for (i, a) in steps.iter().enumerate() {
        for b in &steps[i + 1..] {
            let ea = write(a);
            let eb = write(b);
            if !conflict(&ea, &eb) {
                continue;
            }
            if !reaches(dependencies, a.name(), b.name())
                && !reaches(dependencies, b.name(), a.name())
            {
                errors.push(Error::OverlappingWrites {
                    a: a.name().to_string(),
                    b: b.name().to_string(),
                });
            }
        }
    }

    let authors: Vec<&P> = steps
        .iter()
        .filter(|p| p.session() == Some(Session::Author))
        .collect();
    for (i, a) in authors.iter().enumerate() {
        for b in &authors[i + 1..] {
            if !reaches(dependencies, a.name(), b.name())
                && !reaches(dependencies, b.name(), a.name())
            {
                errors.push(Error::SharedSession {
                    a: a.name().to_string(),
                    b: b.name().to_string(),
                });
            }
        }
    }
}

/// `None` means the whole project; `Some([])` means it writes nothing.
fn write<P: StepView>(p: &P) -> Option<Vec<PathBuf>> {
    if p.approval_of().is_some() {
        return Some(vec![]);
    }
    // Divergences do not declare `writes`: orquesta confines them to their own directory.
    if p.divergence_mode().is_some() {
        return Some(vec![Path::new(crate::divergence::DIR).join(p.name())]);
    }
    let paths = p.writes()?;
    let mut out = Vec::new();
    for r in paths {
        let r = without_dot(r);
        if r.as_os_str().is_empty() {
            return None;
        }
        out.push(r);
    }
    Some(out)
}

fn overlap(a: &Path, b: &Path) -> bool {
    a.starts_with(b) || b.starts_with(a)
}

fn conflict(a: &Option<Vec<PathBuf>>, b: &Option<Vec<PathBuf>>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => {
            !a.is_empty() && !b.is_empty() && a.iter().any(|x| b.iter().any(|y| overlap(x, y)))
        }
        (None, Some(b)) | (Some(b), None) => !b.is_empty(),
        (None, None) => true,
    }
}

pub fn reaches(deps: &BTreeMap<String, Vec<String>>, from: &str, to: &str) -> bool {
    if from == to {
        return true;
    }
    let mut seen = BTreeSet::new();
    let mut stack = deps.get(from).cloned().unwrap_or_default();
    while let Some(n) = stack.pop() {
        if n == to {
            return true;
        }
        if !seen.insert(n.clone()) {
            continue;
        }
        if let Some(ds) = deps.get(&n) {
            stack.extend(ds.iter().cloned());
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plan(steps: &str) -> Combination {
        let raw: crate::combination::RawCombination =
            serde_saphyr::from_str(&format!("steps:\n{steps}")).unwrap();
        crate::combination::from_raw_for_test(raw)
    }

    fn step(name: &str, extra: &str) -> String {
        format!(
            "  - name: {name}\n    harness: claude\n    model: m\n    session: new\n    task: t\n{extra}"
        )
    }

    fn author_step(name: &str, extra: &str) -> String {
        format!(
            "  - name: {name}\n    harness: claude\n    model: m\n    session: author\n    task: t\n{extra}"
        )
    }

    #[test]
    fn without_dependencies_plan_is_still_the_chain() {
        let c = plan(&format!(
            "{}{}{}",
            step("a", "    writes: [docs/a/]\n"),
            step("b", "    writes: [docs/b/]\n"),
            step("c", "    writes: [docs/c/]\n")
        ));
        let g = build(&c);
        assert_eq!(g.mode, Mode::Linear);
        assert!(g.errors.is_empty(), "{:?}", g.errors);
        assert_eq!(g.dependencies["b"], vec!["a"]);
        assert_eq!(g.waves, vec![vec!["a"], vec!["b"], vec!["c"]]);
        assert_eq!(g.max_width(), 1);
    }

    #[test]
    fn two_branches_and_a_join_form_parallel_waves() {
        let c = plan(&format!(
            "{}{}{}",
            step("a", "    writes: [docs/a/]\n    depends_on: []\n"),
            step("b", "    writes: [docs/b/]\n    depends_on: []\n"),
            step("c", "    writes: [docs/c/]\n    depends_on: [a, b]\n")
        ));
        let g = build(&c);
        assert_eq!(g.mode, Mode::Dag);
        assert!(g.errors.is_empty(), "{:?}", g.errors);
        assert_eq!(g.waves, vec![vec!["a", "b"], vec!["c"]]);
        assert_eq!(g.max_width(), 2);
        assert_eq!(g.dependencies["c"], vec!["a", "b"]);
    }

    #[test]
    fn nonexistent_dependency_or_cycle_are_rejected() {
        let c = plan(&format!(
            "{}{}",
            step("a", "    writes: [docs/a/]\n    depends_on: [x]\n"),
            step("b", "    writes: [docs/b/]\n    depends_on: []\n")
        ));
        let g = build(&c);
        assert!(
            g.errors
                .iter()
                .any(|e| matches!(e, Error::MissingDependency { .. })),
            "{:?}",
            g.errors
        );

        let c = plan(&format!(
            "{}{}",
            step("a", "    writes: [docs/a/]\n    depends_on: [b]\n"),
            step("b", "    writes: [docs/b/]\n    depends_on: [a]\n")
        ));
        let g = build(&c);
        assert!(
            g.errors.iter().any(|e| matches!(e, Error::Cycle { .. })),
            "{:?}",
            g.errors
        );
    }

    #[test]
    fn linear_plan_is_not_mixed_with_dag() {
        let c = plan(&format!(
            "{}{}",
            step("a", "    writes: [docs/a/]\n"),
            step("b", "    writes: [docs/b/]\n    depends_on: []\n")
        ));
        let g = build(&c);
        assert!(
            g.errors
                .iter()
                .any(|e| matches!(e, Error::MissingDependsOn { .. })),
            "{:?}",
            g.errors
        );
    }

    #[test]
    fn two_overlapping_writes_need_order() {
        let c = plan(&format!(
            "{}{}",
            step("a", "    writes: [docs/a/]\n    depends_on: []\n"),
            step("b", "    writes: [docs/a/b/]\n    depends_on: []\n")
        ));
        let g = build(&c);
        assert!(
            g.errors
                .iter()
                .any(|e| matches!(e, Error::OverlappingWrites { .. })),
            "{:?}",
            g.errors
        );

        let c = plan(&format!(
            "{}{}",
            step("a", "    writes: [docs/a/]\n    depends_on: []\n"),
            step("b", "    writes: [docs/a/b/]\n    depends_on: [a]\n")
        ));
        let g = build(&c);
        assert!(g.errors.is_empty(), "{:?}", g.errors);
    }

    #[test]
    fn writing_whole_project_also_needs_order() {
        let c = plan(&format!(
            "{}{}",
            step("a", "    depends_on: []\n"),
            step("b", "    writes: [docs/b/]\n    depends_on: []\n")
        ));
        let g = build(&c);
        assert!(
            g.errors
                .iter()
                .any(|e| matches!(e, Error::OverlappingWrites { .. })),
            "{:?}",
            g.errors
        );

        let c = plan(&format!(
            "{}{}",
            step("a", "    depends_on: []\n"),
            step("b", "    writes: [docs/b/]\n    depends_on: [a]\n")
        ));
        let g = build(&c);
        assert!(g.errors.is_empty(), "{:?}", g.errors);
    }

    #[test]
    fn two_author_fixes_do_not_run_in_parallel() {
        let c = plan(&format!(
            "{}{}{}",
            step("author", "    writes: [docs/a/]\n    depends_on: []\n"),
            author_step("b", "    writes: [docs/b/]\n    depends_on: [author]\n"),
            author_step("c", "    writes: [docs/c/]\n    depends_on: [author]\n")
        ));
        let g = build(&c);
        assert!(
            g.errors
                .iter()
                .any(|e| matches!(e, Error::SharedSession { .. })),
            "{:?}",
            g.errors
        );

        let c = plan(&format!(
            "{}{}{}",
            step("author", "    writes: [docs/a/]\n    depends_on: []\n"),
            author_step("b", "    writes: [docs/b/]\n    depends_on: [author]\n"),
            author_step("c", "    writes: [docs/c/]\n    depends_on: [b]\n")
        ));
        let g = build(&c);
        assert!(g.errors.is_empty(), "{:?}", g.errors);
    }

    #[test]
    fn gate_depends_on_approved_step() {
        let c = plan(&format!(
            "{}{}",
            step("a", "    writes: [docs/a/]\n    depends_on: []\n"),
            "  - name: audit\n    approves: a\n    depends_on: []\n"
        ));
        let g = build(&c);
        assert_eq!(g.dependencies["audit"], vec!["a"]);
        assert!(g.errors.is_empty(), "{:?}", g.errors);
        assert_eq!(g.waves, vec![vec!["a"], vec!["audit"]]);
    }

    #[test]
    fn divergence_writes_its_own_space() {
        let c = plan(&format!(
            "{}{}",
            "  - name: idea\n    harness: claude\n    model: m\n    session: new\n    task: t\n    divergence: [generalize, change-deliverable, eliminate]\n    depends_on: []\n",
            step("other", "    writes: [docs/]\n    depends_on: []\n")
        ));
        let g = build(&c);
        assert!(g.errors.is_empty(), "{:?}", g.errors);
        assert_eq!(g.waves, vec![vec!["idea", "other"]]);
    }

    #[test]
    fn review_in_its_dir_does_not_clash_with_author() {
        let c = plan(&format!(
            "{}{}",
            step("author", "    writes: [docs/]\n    depends_on: []\n"),
            step(
                "review",
                "    writes: [.orquesta-review/review/]\n    shape: review\n    depends_on: []\n"
            )
        ));
        let g = build(&c);
        assert!(g.errors.is_empty(), "{:?}", g.errors);
        assert_eq!(g.waves, vec![vec!["author", "review"]]);
    }

    #[test]
    fn random_plan_accepts_order_and_rejects_cycle() {
        // xorshift generator with a fixed seed: the test runs the same way on every run, with no dependencies.
        let mut s: u64 = 0x9E3779B97F4A7C15;
        let mut next = || {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            s
        };
        // Each step `pk` writes to its own directory and declares its dependencies.
        let plan_of = |n: usize, deps: &[Vec<usize>]| -> String {
            (0..n)
                .map(|k| {
                    let list: Vec<String> = deps[k].iter().map(|d| format!("p{d}")).collect();
                    step(
                        &format!("p{k}"),
                        &format!(
                            "    writes: [docs/p{k}/]\n    depends_on: [{}]\n",
                            list.join(", ")
                        ),
                    )
                })
                .collect()
        };
        for _ in 0..300 {
            let n = 2 + (next() % 7) as usize;
            // `deps[j]` lists the i < j that pj depends on; each edge appears with probability 1/3.
            let mut deps: Vec<Vec<usize>> = Vec::with_capacity(n);
            let mut edges = Vec::new();
            for j in 0..n {
                let mut dj = Vec::new();
                for i in 0..j {
                    if next() % 3 == 0 {
                        dj.push(i);
                        edges.push((i, j));
                    }
                }
                deps.push(dj);
            }

            let g = build(&plan(&plan_of(n, &deps)));
            assert!(g.errors.is_empty(), "{:?}", g.errors);
            let total: usize = g.waves.iter().map(Vec::len).sum();
            assert_eq!(total, n);
            let wave_of = |name: &str| {
                g.waves
                    .iter()
                    .position(|wave| wave.iter().any(|x| x == name))
                    .unwrap_or_else(|| panic!("{name} is not in the waves"))
            };
            for (j, dependencies) in deps.iter().enumerate() {
                for &i in dependencies {
                    assert!(
                        wave_of(&format!("p{i}")) < wave_of(&format!("p{j}")),
                        "p{j} comes before its dependency p{i}: {:?}",
                        g.waves
                    );
                }
            }

            // With an edge i<j, the reverse `pi depends_on pj` closes a cycle: validation rejects it.
            if let Some(&(i, j)) = edges.first() {
                let mut cycle = deps.clone();
                cycle[i].push(j);
                let g = build(&plan(&plan_of(n, &cycle)));
                assert!(
                    g.errors.iter().any(|e| matches!(e, Error::Cycle { .. })),
                    "{:?}",
                    g.errors
                );
            }
        }
    }
}
