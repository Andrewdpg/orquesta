use clap::Parser;
use orquesta::cli::Cli;
use orquesta_core::Locale;
use orquesta_domain::verb::Verb;
use orquesta_presentation::cli_text::command;

/// Splits the text the way the shell would for this case: it separates on spaces and removes the
/// double quotes the text uses to mark example values.
fn split(text: &str) -> Vec<String> {
    let mut parts = Vec::new();
    let mut current = String::new();
    let mut between_quotes = false;
    for c in text.chars() {
        match c {
            '"' => between_quotes = !between_quotes,
            ' ' | '\t' if !between_quotes => {
                if !current.is_empty() {
                    parts.push(std::mem::take(&mut current));
                }
            }
            _ => current.push(c),
        }
    }
    if !current.is_empty() {
        parts.push(current);
    }
    parts
}

/// The Q-3 contract: if `clap` changes and the pending item's text does not, this test fails. The
/// first word (`orquesta`) is the program name, not a repeated argument.
#[test]
fn each_verb_text_parses_with_clap() {
    let verbs = [
        Verb::Review,
        Verb::Fix,
        Verb::Continue,
        Verb::ApproveCombination,
        Verb::ApproveOutput {
            step: "autor".into(),
        },
        Verb::ApproveJob,
        Verb::Run,
        Verb::Check,
        Verb::Pause,
        Verb::Close,
        Verb::Resume,
        Verb::RejectCombination,
        Verb::RejectOutput {
            step: "autor".into(),
        },
        Verb::Decide {
            question: "Q-1".into(),
        },
        Verb::DecideAnswer {
            question: "Q-1".into(),
        },
        Verb::DecideDelegate {
            question: "Q-1".into(),
        },
        Verb::DecideResearch {
            question: "Q-1".into(),
        },
        Verb::DecideBlock {
            question: "Q-1".into(),
        },
        Verb::DecideAssumption {
            question: "Q-1".into(),
        },
        Verb::CatchUp,
        Verb::Open,
        Verb::Approve,
        Verb::Reject,
        Verb::Add,
        Verb::Module,
        Verb::Link,
        Verb::Scope,
        Verb::AdoptScope,
        Verb::ScopeAck,
        Verb::AcceptBase,
        // Not `Rounds`: its number is a placeholder (`--more <n>`) and clap rightly rejects it.
        Verb::New,
        Verb::Research,
        Verb::PrepareProposal,
        Verb::PrepareTest,
        Verb::RecreateService,
    ];
    for locale in Locale::ALL {
        for verb in &verbs {
            let text = command(verb, "t", locale);
            let parts = split(&text);
            assert_eq!(
                parts.first().map(String::as_str),
                Some("orquesta"),
                "{verb:?} -> {text}"
            );
            if let Err(e) = Cli::try_parse_from(parts.iter().map(String::as_str)) {
                panic!("{verb:?} -> {text}: {e}");
            }
        }
    }
}

/// Saving the preparation is a UI action, not a subcommand: its text says so.
#[test]
fn save_preparation_is_not_a_cli_command() {
    let text = command(&Verb::SavePreparation, "t", Locale::En);
    assert!(!text.starts_with("orquesta "), "{text}");
}
