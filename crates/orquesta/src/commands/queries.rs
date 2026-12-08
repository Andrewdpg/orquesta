//! The read-only queries about the project.

use super::{ago, baselines_text};
use crate::cli::{Activity, Changes, Pending, State, Workspace};
use crate::error::{Output, R};
use crate::say::Line;
use crate::say::queries::{self as say, agent_word};
use orquesta_core::Locale;
use orquesta_domain::job::Stage;
use orquesta_engine::job::{self};

use orquesta_core::{Discard, Discardable};
use orquesta_engine::changes;
use orquesta_presentation::{cli_text, view};
use orquesta_views::{activity, pending};
use std::path::Path;

/// The jobs of one project as JSON values; a job that cannot be read is an `{"error": …}`.
fn state_json(root: &Path, language: orquesta_core::Locale) -> Vec<serde_json::Value> {
    orquesta_views::rows::state(root)
        .into_iter()
        .map(|f| match f {
            Ok(f) => serde_json::to_value(view::Row::from_engine(&f))
                .discard(Discard::View)
                .unwrap_or_default(),
            Err(e) => serde_json::json!({ "error": orquesta_core::Message::message(&e, language) }),
        })
        .collect()
}

/// `status`: this project's jobs, or with `--workspace <dir>` those of every project the workspace
/// there declares, so it can be read from outside any project folder.
pub fn state(root: &Path, a: State, language: Locale) -> R<Output> {
    let Some(workspace) = a.workspace.as_deref().map(Path::new) else {
        return project_state(root, a.json, language);
    };
    let manifest = orquesta_engine::workspace::read(workspace)?;
    let mut all = Vec::new();
    for p in manifest.projects.iter().filter(|p| !p.archived) {
        let (dir, exists) = orquesta_engine::workspace::resolve_with_existence(workspace, &p.root)?;
        if a.json {
            for mut row in state_json(&dir, language) {
                row["project"] = serde_json::json!(p.id);
                all.push(row);
            }
            continue;
        }
        println!("== {} ({})", p.name, dir.display());
        if exists {
            project_state(&dir, false, language)?;
        } else {
            eprintln!(
                "{}",
                crate::say::config::Catalog::RootMissing {
                    root: &dir.display().to_string()
                }
                .text(language)
            );
        }
    }
    if a.json {
        println!("{}", serde_json::Value::Array(all));
    }
    Ok(Output::ok())
}

fn project_state(root: &Path, json: bool, language: Locale) -> R<Output> {
    if json {
        println!("{}", serde_json::Value::Array(state_json(root, language)));
        return Ok(Output::ok());
    }
    for row in orquesta_views::rows::state(root) {
        match row {
            Ok(f) => {
                println!(
                    "{:<24} {:<14} {:<10} {:?}/{} · {}",
                    f.id,
                    f.job.module.as_deref().unwrap_or("-"),
                    f.job.stage().name().to_string(),
                    f.job.harness,
                    f.job.model,
                    say::State::Summary {
                        runs: f.runs,
                        usd: f.cost_usd,
                        no_data: f.no_cost_data,
                        seconds: f.seconds,
                        rejections: f.rejections,
                        cap: f.job.max_cost(),
                    }
                    .text(language)
                );
                if let Some(b) = &f.job.baselines {
                    let now = orquesta_core::now_unix();
                    println!(
                        "{}{} · {}",
                        say::State::Baselines.text(language),
                        baselines_text(&b.outcome, language),
                        ago(now.saturating_sub(b.unix), language)
                    );
                }
                if let Some(e) = &f.in_progress {
                    let activity = match e.no_activity {
                        Some(seconds) => say::State::NoActivity { seconds }.text(language),
                        None => say::State::NotStarted.text(language),
                    };
                    println!("  → {}: {}/{} · {activity}", e.step, e.ready_nodes, e.total);
                    for element in &e.elements {
                        println!(
                            "    {:<24} {:<9} {}  {} {}",
                            element.name,
                            agent_word(element.ready, language),
                            say::State::Agent {
                                events: element.events,
                                tools: element.tools,
                                seconds: element.seconds,
                                errors: element.errors,
                            }
                            .text(language),
                            say::State::last(language),
                            if element.last.is_empty() {
                                "-"
                            } else {
                                &element.last
                            },
                        );
                    }
                }
            }
            Err(e) => eprintln!("error: {}", e.message(language)),
        }
    }
    Ok(Output::ok())
}

pub fn pending(root: &Path, a: Pending, language: Locale) -> R<Output> {
    let list = pending::pending(root)?;
    if a.json {
        let rows: Vec<_> = list
            .iter()
            .map(|p| {
                serde_json::to_value(view::Pending::from_engine(p, language))
                    .discard(Discard::View)
                    .unwrap_or_default()
            })
            .collect();
        println!("{}", serde_json::Value::Array(rows));
    } else if list.is_empty() {
        println!("{}", say::Pending::Nothing.text(language));
    } else {
        for (i, p) in list.iter().enumerate() {
            if i > 0 {
                println!();
            }
            let title = cli_text::title(&p.action, language);
            match &p.module {
                Some(module) => println!("{} · {} · {}", p.job, module, title),
                None => println!("{} · {}", p.job, title),
            }
            println!(
                "{}{}",
                say::Pending::Why.text(language),
                p.reason.get(language)
            );
            for e in &p.evidence {
                println!("{}{e}", say::Pending::LookAt.text(language));
            }
            println!(
                "{}{}",
                say::Pending::Consequence.text(language),
                p.consequence.get(language)
            );
            println!(
                "{}{}",
                say::Pending::Command.text(language),
                cli_text::command(&p.action, &p.job, language)
            );
            for a in &p.alternatives {
                println!(
                    "{}{} · {}",
                    say::Pending::Or.text(language),
                    cli_text::title(&a.action, language),
                    cli_text::command(&a.action, &p.job, language)
                );
            }
        }
    }
    Ok(Output::ok())
}

pub fn activity(root: &Path, a: Activity, language: Locale) -> R<Output> {
    let list = activity::activity(root)?;
    if a.json {
        let rows: Vec<_> = list
            .iter()
            .map(|a| {
                serde_json::to_value(view::Activity::from_engine(a, language))
                    .discard(Discard::View)
                    .unwrap_or_default()
            })
            .collect();
        println!("{}", serde_json::Value::Array(rows));
    } else if list.is_empty() {
        println!("{}", say::Activity::Nothing.text(language));
    } else {
        for (i, a) in list.iter().enumerate() {
            if i > 0 {
                println!();
            }
            let total = a.total_steps.map(|n| format!("/{n}")).unwrap_or_default();
            let amount = a
                .no_activity
                .map(|s| ago(s, language))
                .unwrap_or_else(|| say::State::NotStarted.text(language));
            let agents = match a.total_agents {
                Some(total) => say::Activity::Agents {
                    ready: a.agents.iter().filter(|g| g.ready).count(),
                    total,
                }
                .text(language),
                None => String::new(),
            };
            // A pause does not cut the agent that is already in flight: the step stays alive.
            let paused = if a.stage == Stage::Paused {
                say::Activity::Paused.text(language)
            } else {
                String::new()
            };
            println!(
                "{}",
                say::Activity::Header {
                    job: &a.job,
                    step_number: a.cursor + 1,
                    total: &total,
                    step: &a.step,
                    amount: &amount,
                    agents: &agents,
                    paused: &paused,
                }
                .text(language)
            );
            // A simple step has a single agent named after the step: its name adds nothing,
            // what it touched is enough.
            if a.agents.len() == 1 && a.agents[0].name == a.step {
                for f in &a.agents[0].files {
                    println!("{}", Line::Wrote { file: f }.text(language));
                }
                for c in &a.agents[0].commands {
                    println!("  {}{c}", say::Activity::Ran.text(language));
                }
            } else {
                for g in &a.agents {
                    println!(
                        "  {:<22} {:<9} {}  {} {}",
                        g.name,
                        agent_word(g.ready, language),
                        ago(g.no_activity, language),
                        say::State::last(language),
                        if g.last.is_empty() { "-" } else { &g.last }
                    );
                    for f in &g.files {
                        println!("  {}", Line::Wrote { file: f }.text(language));
                    }
                    for c in &g.commands {
                        println!("    {}{c}", say::Activity::Ran.text(language));
                    }
                }
            }
            for l in &a.growths {
                println!("{}{}", say::Activity::Grew.text(language), l.get(language));
            }
        }
    }
    Ok(Output::ok())
}

pub fn changes(root: &Path, a: Changes, language: Locale) -> R<Output> {
    let id = job::verify_id(&a.job)?;
    let mut repos_in = changes::state(root, &id)?;
    changes::with_counts(root, &id, &mut repos_in);
    if a.json {
        println!(
            "{}",
            serde_json::to_string(&repos_in)
                .discard(Discard::View)
                .unwrap_or_default()
        );
        return Ok(Output::ok());
    }
    if repos_in.is_empty() {
        println!("{}", say::Changes::None { job: &a.job }.text(language));
        return Ok(Output::ok());
    }
    for (i, repo) in repos_in.iter().enumerate() {
        if i > 0 {
            println!();
        }
        if repos_in.len() > 1 {
            println!("{}", repo.repo);
        }
        for m in &repo.messages {
            println!(
                "{}",
                say::Changes::Message {
                    step: &m.step,
                    by_agent: m.by_agent
                }
                .text(language)
            );
            for line in m.text.lines() {
                println!("    {line}");
            }
        }
        let pending: Vec<_> = repo.files.iter().filter(|a| a.pending).collect();
        for a in &pending {
            println!(
                "{}{} · {}",
                say::Changes::Pending.text(language),
                a.file,
                a.steps.join(", ")
            );
        }
        if pending.is_empty() {
            println!("{}", say::Changes::NothingToCommit.text(language));
        }
        let committed = repo.files.len() - pending.len();
        if committed > 0 {
            println!(
                "{}",
                say::Changes::AlreadyCommitted { count: committed }.text(language)
            );
        }
    }
    Ok(Output::ok())
}

/// `workspace init`: shows the manifest the repos under the folder would give, or with `--yes` writes it.
fn workspace_init(dir: &str, name: Option<&str>, yes: bool, language: Locale) -> R<Output> {
    let dir = Path::new(dir);
    if yes {
        let (_, target) = orquesta_engine::workspace::init(dir, name)?;
        println!(
            "{}",
            crate::say::config::Tools::WorkspaceWritten {
                target: &target.display().to_string()
            }
            .text(language)
        );
        return Ok(Output::ok());
    }
    let manifest = orquesta_engine::workspace::propose(dir, name)?;
    print!("{}", orquesta_engine::workspace::to_text(&manifest)?);
    eprintln!(
        "{}",
        crate::say::config::Tools::WorkspaceProposed {
            projects: manifest.projects.len()
        }
        .text(language)
    );
    Ok(Output::ok())
}

pub fn workspace(root: &Path, a: Workspace, language: Locale) -> R<Output> {
    if let Some(crate::cli::WorkspaceAction::Init { dir, name, yes }) = &a.action {
        return workspace_init(dir, name.as_deref(), *yes, language);
    }
    let root = a.workspace.as_deref().map(Path::new).unwrap_or(root);
    if a.json {
        let v = view::workspace::view(root, language)?;
        println!("{}", serde_json::to_string(&v)?);
    } else {
        print!("{}", view::workspace::text(root, language)?);
    }
    Ok(Output::ok())
}
