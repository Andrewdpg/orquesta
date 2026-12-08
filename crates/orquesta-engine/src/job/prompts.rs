use crate::R;
use crate::baselines;
use orquesta_domain::floor;
use std::path::Path;

/// The shape of a review, which `findings::count` checks. It goes in the reviewer's prompt, whether
/// orquesta or whoever wrote the combination put it together: the reviewer has to know what is asked.
pub(super) const REVIEW_SHAPE: &str = "Write your review to `{review}` with this shape, which orquesta checks before moving on:

## 1. Title of the finding

**Evidence.** …
**Consequence.** …
**What to change.** …
**Environment.** What in the test environment could produce this result without the claimed mechanism, and how it is ruled out.
**Files.** The project files the finding is about, in backticks and separated by commas, or `none`. Orquesta uses them to tell whether the author can apply the finding.

Number from 1 without gaps. You can put context before the first finding and unnumbered `## ` sections at the end. If you find nothing, write a `## Claims reviewed` section with the author's claims you checked and, for each one, what in the environment could have fabricated it and how you ruled that out; then, a line that says exactly `No findings.`";

/// The shape of the answer to a fix, which `findings::verify_answer` checks.
pub(super) const ANSWER_SHAPE: &str = "When you finish, answer with one line per finding, with this shape, which orquesta checks against the review:

1. applied: why
2. partially applied: what yes and what not
3. discarded: why

All the findings, each one once.";

pub(super) const PROMPT_INSTRUMENT: &str = "

You are the measuring instrument of this job: another agent will implement afterwards, without being able to touch what you write, and what certifies its work is your instrument. Write it from what was requested and the design, not from an implementation. Include the cases that must fail and, if it is an experiment, a control that shows the phenomenon can happen in this environment.

When you finish, write the manifest to `{dir}/instrument.yaml`, with this shape, which orquesta checks:

paths: [the instrument's paths, relative; include the configuration that building and running depend on (package.json, pytest.ini, conftest.py, Cargo.toml…), because they are frozen for the author]
build: the command that builds it; it has to pass already
run: the command that runs it; it has to FAIL now, without an implementation, and pass afterwards
controls: [{name: …, command: …, wait: pass | failure | {code: N}}]   # optional

If needed, write stubs of the interface the author will fill in so that the instrument compiles. The stubs do not go in `paths`: what is in `paths` is frozen and the author could not fill it in.";

pub(super) const PROMPT_STRUCTURE: &str = "

Before anyone writes the deliverable, propose its structure. Write it to `{file}`: a person will approve it as a document, before any file exists, and afterwards orquesta will check that the deliverable follows it.

It is a YAML with `name`, `description`, `prefixes`, `types` and `structure`, and optionally `line_cap` (it is only a notice) and `part_of: <template>` if you started from one in the catalog. The project's conventions take precedence over the template: adapt it to what the job asks for. Do not write a `diagrams` section: the formats and their validators belong to the operator, and orquesta rejects a structure that brings one. Name only formats already declared. The project's: {formats}; if you start from a template, its formats count too.

The exact shape, with an example that orquesta accepts (each field of a type is `text`, a closed list of values or `[PREFIX]` for references; a section asks for a diagram with `diagram: required`):

```yaml
{example}```

{templates}";

pub(super) const PROMPT_DELIVERABLE: &str = "

Your task is to write the deliverable now: it does not exist yet, and you create it, file by file, in `{deliverable}`. Its structure was already approved and is in `{structure}`: create every file and folder it asks for, with its sections, IDs, fields and diagrams. Each section is a `##` heading with its exact title. The `fields` of a type go as YAML frontmatter between `---` at the start of the file, and in a type with `name` they include `id`, which matches the ID in the file name. Each section's guide says what goes in it. Write for people, in full prose. When you finish, orquesta checks that what you wrote follows that structure.";

pub(super) const PROMPT_STRUCTURE_REVIEWER: &str = "

The deliverable in `{deliverable}` follows an approved structure, and orquesta already checked the mechanical part: files, sections, IDs, fields and that each required diagram exists and passes its validator. Judge what is not mechanical:
- that it is written for people, in full prose and not in loose phrases;
- that the data model is complete and understandable;
- that each diagram says something and is not there just to comply;
- that the process (rounds, requests and answers from the owner) is not inside the deliverable; the operator keeps it in `.orquesta/`;
- if a file went over `line_cap`{notices}, whether it is badly split or truly has that much to say.";

/// What a review that reaches branches that wrote in parallel receives (review 11, step 10).
pub(super) const PROMPT_INTEGRATION_REVIEWER: &str = "

## Parallel branches

This job had steps that wrote to the project in parallel, without seeing what the other was doing:
{branches}
Besides reviewing each one, look for design conflicts between them: one branch may have changed something another depended on (for example, how two parts communicate) without any diff showing it, because they touched different files. What each branch changed is in `{changes}`. For each conflict, say which intention should win and why; if you cannot decide it, ask.
";

pub(super) const PROMPT_RESEARCH_REVIEWER: &str = "

Also review the research in `{dir}`. Orquesta already checked the mechanical part: that each area to research in the approved map has its folder, that each finding has its source and that each quote appears in it. Judge what is not mechanical:
- whether each area answers its questions or dodges them;
- whether the sources are the right ones, and whether what a representative said is taken as if the stakeholder had said it;
- whether the deliverable uses what was found.{annotated}";

pub(super) const PROMPT_FOLLOW_UP: &str = "Pick up where you left off and finish what was asked.";

pub(super) const PROMPT_UP_TO_DATE: &str = "News reached this job. For each item, decide whether it affects what you did. If it does, fix it and update or remove the `ASSUMPTION` marks that no longer apply; if it does not, say so with the reason. At the end, list item by item what you did.";

pub(super) const PROMPT_BASELINES: &str = "The project's baselines do not pass.

Fix what fails so that they pass. Do not change the baselines or the checks to dodge the failure.";

/// The last line of every prompt: the instructions are in English, the answer goes in the person's
/// language unless `language` in the global config forces one.
pub(super) fn respond_in(language: Option<orquesta_core::Locale>) -> String {
    match language {
        Some(l) => format!("\n\nRespond in {}.", l.english_name()),
        None => "\n\nRespond in the language the person writes in.".to_string(),
    }
}

/// The prompt as the agent receives it: with the language line of the global config at the end.
pub(crate) fn with_language(prompt: &str) -> String {
    format!("{prompt}{}", respond_in(orquesta_env::config::language()))
}

pub(super) fn path_list(paths: &[String]) -> String {
    paths
        .iter()
        .map(|r| format!("`{r}`"))
        .collect::<Vec<_>>()
        .join(", ")
}

pub(super) fn write_limit(writes: Option<&[String]>, questions: &str) -> String {
    match writes {
        Some(paths) if questions.is_empty() => format!(
            "\n\nThe project is mounted read-only: you can write only to {}.",
            path_list(paths)
        ),
        Some(paths) => format!(
            "\n\nThe project is mounted read-only: you can write only to {} and to the questions directory `{questions}`.",
            path_list(paths)
        ),
        None => String::new(),
    }
}

pub(super) fn reading_material(context: &[String]) -> String {
    if context.is_empty() {
        String::new()
    } else {
        format!(
            "\n\nReading material outside the project: {}.",
            path_list(context)
        )
    }
}

pub(super) fn author_instructions(
    writes: Option<&[String]>,
    context: &[String],
    questions: &str,
) -> String {
    format!(
        "{}{}",
        write_limit(writes, questions),
        reading_material(context)
    )
}

/// What a step that only writes its report gets instead of the question protocol: it has no questions
/// channel, so a doubt is a finding in the report.
pub(super) fn doubts_as_findings() -> String {
    "\n\nYou have no channel to ask the person questions: do not stop for a doubt and do not ask. Write every doubt you cannot settle with what you can read as a finding in your report, under a `## Open doubts` heading: what you could not settle, what depends on it, and who or what could answer it. Finish the report with everything that does not depend on those doubts.".to_string()
}

/// What the jobs this one starts from left: files, what has been deleted since then, and the
/// handoff notes of their steps.
pub(super) fn origin_instructions(o: &[crate::links::FromOrigin]) -> String {
    let mut s = String::new();
    for d in o {
        if !d.accessible {
            s.push_str(&format!(
                "\n\nNotice: the origin job `{}` in `{}` could not be read; carry on with what you have.",
                d.job,
                d.root.display()
            ));
            continue;
        }
        s.push_str(&format!("\n\nThis job starts from `{}`.", d.job));
        if !d.files.is_empty() {
            let l: Vec<String> = d.files.iter().map(|a| a.display().to_string()).collect();
            s.push_str(&format!("\nWhat it wrote, read-only: {}.", path_list(&l)));
        }
        if !d.deleted_files.is_empty() {
            s.push_str(&format!(
                "\nDeleted since then: {}.",
                path_list(&d.deleted_files)
            ));
        }
        if !d.notes.is_empty() {
            s.push_str("\nIts handoff notes:");
            for (step, text) in &d.notes {
                s.push_str(&format!("\n### {step}\n{}", text.trim()));
            }
        }
    }
    s
}

/// The project's guidelines always reach the author: they are its conventions, not the agent's.
pub(super) fn guidelines(root: &Path) -> R<String> {
    let Some(b) = baselines::read(root)? else {
        return Ok(String::new());
    };
    if b.guidelines.is_empty() {
        return Ok(String::new());
    }
    Ok(format!(
        "\n\nProject guidelines: {}. The project's baselines take precedence over the agent's preferences.",
        path_list(&b.guidelines)
    ))
}

/// The instruction for the commit message that every step writing outside `.orquesta*` receives.
/// `path` is where it leaves it: whoever mounts that folder builds it, it is not written by hand
/// (review 11, R12).
pub(super) fn message_instructions(path: &str) -> String {
    format!(
        "\n\nWhen you finish, write to `{path}` a suggested commit message for each repo you touched, with this shape:\n\n<repo>: <message>\n\nUse `.` for the project and the relative path for a nested repo (for example `repos/api`). The message is in the imperative and says what changes and why."
    )
}

/// The handoff note: whoever follows this job starts in a new session with it in the prompt.
pub(super) fn note_instructions(path: &str) -> String {
    format!(
        "\n\nWhen you finish, write your handoff note to `{path}`: what you know and did not end up written in what you delivered. Whoever continues this job starts from scratch with this note, without your conversation. Brief, in three parts: what you read and what matters from it, what you ruled out and why, what was left half done. Write the essentials in the note itself: do not point to another file to understand it, because whoever continues will not open it. Orquesta checks that it exists."
    )
}

/// How an author asks for something the environment lacks. Orquesta checks the file and turns it into a
/// proposal that a person saves; the agent cannot change the environment itself.
pub(super) fn needs_instructions(path: &str) -> String {
    format!(
        "\n\nIf you cannot do what you were asked because the environment lacks something (a package, a tool, a check), do not work around it: write `{path}` and stop. Its shape: `needs:` and a list of entries `{{kind, name, why, check}}`. `kind` is `apt`, `pip` or `npm` (`name` is the package), `dockerfile-line` (`name` is one line starting with RUN, ENV or ARG) or `baseline` (`name` is a lowercase slug and `check` the command that measures it). `why` says what you needed it for. `check` is optional for packages: a command that must pass once it is installed. Orquesta turns it into a proposal; a person saves it and then this step runs again."
    )
}

/// An author step that the one starting in a new session follows: what was asked of it (except for
/// the author, whose task goes separately) and its handoff note.
pub(super) struct HandedOff {
    pub step: String,
    pub request: Option<String>,
    pub note: String,
}

/// The most of an earlier step's request that a later prompt repeats. A catch-up request carries the
/// whole diff of an origin: repeated for every earlier catch-up it made a follow-up prompt 4 times as
/// big (686 KB, US$1.6 per run in the incident of 2026-11-25). The step's note says what matters.
const HANDOFF_REQUEST_CAP: usize = 3000;

fn capped_request(request: &str) -> String {
    let request = request.trim();
    if request.chars().count() <= HANDOFF_REQUEST_CAP {
        return request.to_string();
    }
    let kept: String = request.chars().take(HANDOFF_REQUEST_CAP).collect();
    let omitted = request.chars().count() - HANDOFF_REQUEST_CAP;
    format!(
        "{kept}\n[… {omitted} more characters of this request are not repeated here: the step's note says what matters]"
    )
}

/// What a step that follows the author's job in a new session receives in the prompt: the author's
/// task and, for each author step it depends on, in plan order, what was asked of it and its note.
pub(super) fn handoff(task: Option<&str>, notes: &[HandedOff]) -> String {
    let mut s =
        String::from("\n\nYou are continuing a job another step started, in a new session.");
    if let Some(t) = task {
        s.push_str(&format!(" What the author was asked:\n---\n{t}\n---"));
    }
    s.push_str("\n\nThe steps that followed, with what they were asked and their handoff note, what they knew and did not write in the deliverable:");
    for t in notes {
        s.push_str(&format!("\n\n### {}", t.step));
        if let Some(p) = &t.request {
            s.push_str(&format!("\nIt was asked:\n---\n{}\n---", capped_request(p)));
        }
        s.push_str(&format!("\n{}", t.note.trim()));
    }
    s.push_str(
        "\n\nDo not reread to confirm what the notes already say: read only what your task needs.",
    );
    s
}

/// The instruction to request new steps. `author_again` is the first author of a direct `new`:
/// there, what is requested replaces implementing. `can_keep_going` only offers resuming the author's
/// session to whoever can do it.
pub(super) fn growth_instructions(path: &str, author_again: bool, can_keep_going: bool) -> String {
    let example = if can_keep_going {
        floor::GROW_EXAMPLE.to_string()
    } else {
        floor::GROW_EXAMPLE.replace("keep_going: true\n", "")
    };
    let mut s = format!(
        "\n\nIf doing your task well needs something the plan does not have (research, exploring variants, another step), do not do it on your own with subagents: request it in `{path}` with this shape, which orquesta accepts:\n\n```yaml\n{example}```\n\nRead-only steps run on their own, with a cap; the ones that write to the project are approved by a person.\n\n`insert_before`, in a new step, names plan steps that have to wait for it: it only works for steps that have not started yet and it only adds waits."
    );
    if can_keep_going {
        s.push_str("\n\n`keep_going: true` adds a step that continues your work when the new steps finish, with your handoff note; it only works if this step is the author or resumes its session (`session: author`).");
    }
    if author_again {
        s.push_str("\n\nIf, on reading, you see this needs more than one step, do not implement: request the steps here.");
    }
    s
}

/// What another open task left uncommitted is in the tree, but nobody has approved it.
pub(super) fn foreign_instructions(foreign: &[crate::changes::Foreign]) -> String {
    if foreign.is_empty() {
        return String::new();
    }
    let list = foreign
        .iter()
        .map(|a| {
            let how = if a.approved {
                "approved, not committed"
            } else {
                "not approved"
            };
            format!("- `{}`: from `{}` ({how})", a.file, a.task)
        })
        .collect::<Vec<_>>()
        .join("\n");
    format!(
        "\n\nThese files have changes from another task that are still not committed:\n{list}\n\nDo not take them as work done: what is not approved can change or be discarded, and its assumptions are not decisions of this task. If your task overlaps with that, say so in your summary and do not build on what is not approved without asking."
    )
}

/// For a reviewer: files in the tree that another open task wrote are not this job's work, so a
/// finding about them cannot be applied here and would never converge.
pub(super) fn foreign_for_reviewer(foreign: &[crate::changes::Foreign]) -> String {
    if foreign.is_empty() {
        return String::new();
    }
    let list = foreign
        .iter()
        .map(|a| format!("- `{}`: from `{}`", a.file, a.task))
        .collect::<Vec<_>>()
        .join("\n");
    format!(
        "\n\nThese files were written by another open task, not by this job:\n{list}\n\nDo not review them and do not report findings about them: the author of this job cannot (and must not) change them, so the finding would repeat in every round. Review only what this job's own steps wrote."
    )
}

/// For a reviewer: what an approved origin wrote is that job's work, read-only here. A finding about it
/// goes to the origin (`orquesta reopen`), not to this job's author, who cannot change it.
pub(super) fn origin_for_reviewer(origins: &[crate::links::FromOrigin]) -> String {
    let mut s = String::new();
    for d in origins
        .iter()
        .filter(|d| d.accessible && !d.files.is_empty())
    {
        let files: Vec<String> = d.files.iter().map(|f| f.display().to_string()).collect();
        s.push_str(&format!(
            "\n\nThese files were written by the origin job `{}`, not by this job: {}. Do not review them and do not report findings about them: this job's author cannot change them, so the finding would repeat in every round. If something in them looks wrong, say so once under a heading that names the origin.",
            d.job,
            path_list(&files)
        ));
    }
    s
}

/// Single-quoted for `sh`: a path with spaces or `$` does not break or inject the command.
pub(in crate::job) fn quotes(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

/// The scope as every agent step must see it: it is the contract of the job, not a suggestion.
/// Empty scope, nothing to say.
pub(super) fn scope_instructions(scope: &orquesta_domain::scope::Scope) -> String {
    if scope.is_empty() {
        return String::new();
    }
    let mut s = String::from(
        "\n\nScope of this job (a decision of the person; the plan and your changes are checked against it):",
    );
    if !scope.inside.is_empty() {
        s.push_str(&format!("\n- Work only on: {}.", path_list(&scope.inside)));
    }
    if !scope.outside.is_empty() {
        s.push_str(&format!(
            "\n- Out of scope, do not change or analyze: {}.",
            path_list(&scope.outside)
        ));
    }
    if !scope.context.is_empty() {
        s.push_str(&format!(
            "\n- Read-only context, never change: {}.",
            path_list(&scope.context)
        ));
    }
    s.push_str("\nIf you find something outside this scope, do not follow it: mention it in one line at most and carry on.");
    s
}

/// What the proposer is told about scope: the person's, or how to derive one from the request.
pub(super) fn proposer_scope(scope: &orquesta_domain::scope::Scope, file: &str) -> String {
    if scope.is_empty() {
        format!(
            "\n\nIf the request names a module, folder or area, also write `{file}` (YAML with lists `inside`, `outside` and `context` of project-relative paths) with what the job covers, what it must not touch and what is read-only context; and split the plan by that module or those paths, not by technical layer. A global analysis (dependency graphs) stays a separate step. If the request names none, do not write the file."
        )
    } else {
        format!(
            "{}\n\nSplit the plan by that scope, not by technical layer: every `writes` has to fall inside it. A global analysis (dependency graphs) stays a separate step.",
            scope_instructions(scope)
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{
        HANDOFF_REQUEST_CAP, capped_request, foreign_for_reviewer, origin_for_reviewer, respond_in,
    };
    use crate::changes::Foreign;
    use orquesta_core::Locale;

    #[test]
    fn a_long_earlier_request_is_not_repeated_whole() {
        assert_eq!(capped_request("  short  "), "short");
        let long = "x".repeat(HANDOFF_REQUEST_CAP + 500);
        let out = capped_request(&long);
        assert!(out.len() < long.len(), "{}", out.len());
        assert!(out.contains("500 more characters"), "{out}");
        // Multi-byte text is cut on a character, not in the middle of one.
        assert!(capped_request(&"ñ".repeat(HANDOFF_REQUEST_CAP + 1)).contains("1 more characters"));
    }

    #[test]
    fn the_reviewer_is_told_which_files_are_not_this_job_s() {
        assert_eq!(foreign_for_reviewer(&[]), "");
        let other = Foreign {
            file: "docs/x.md".into(),
            task: "other-job".into(),
            approved: false,
        };
        let text = foreign_for_reviewer(&[other]);
        assert!(text.contains("- `docs/x.md`: from `other-job`"), "{text}");
    }

    #[test]
    fn the_reviewer_is_told_what_an_origin_wrote_is_not_this_job_s() {
        use crate::links::FromOrigin;
        let origin = |accessible, files: &[&str]| FromOrigin {
            job: "origin-job".into(),
            root: "/r".into(),
            files: files.iter().map(Into::into).collect(),
            deleted_files: Vec::new(),
            notes: Vec::new(),
            accessible,
        };
        assert_eq!(origin_for_reviewer(&[origin(true, &[])]), "");
        assert_eq!(origin_for_reviewer(&[origin(false, &["/r/a.md"])]), "");
        let text = origin_for_reviewer(&[origin(true, &["/r/a.md"])]);
        assert!(
            text.contains("`origin-job`") && text.contains("/r/a.md"),
            "{text}"
        );
    }

    #[test]
    fn the_answer_goes_in_the_person_s_language_unless_the_config_forces_one() {
        assert_eq!(
            respond_in(None),
            "\n\nRespond in the language the person writes in."
        );
        assert_eq!(respond_in(Some(Locale::Es)), "\n\nRespond in Spanish.");
    }
}
