//! The help of the command line in the person's language. The derive carries the English text;
//! the Spanish one comes from `help_es.tsv` (`English<TAB>Spanish`, one line per text), applied on
//! the whole command tree. `tests/help.rs` walks the tree: a text without its Spanish line fails.

use clap::{Arg, ArgAction, Command};
use orquesta_core::Locale;

const SPANISH: &str = include_str!("help_es.tsv");

/// The Spanish of an English help text, if the table has it.
pub fn spanish(english: &str) -> Option<&'static str> {
    SPANISH
        .lines()
        .filter_map(|l| l.split_once('\t'))
        .find(|(en, _)| *en == english)
        .map(|(_, es)| es)
}

/// The language the person asks for in `--lang`, read before `clap` parses (the help is built first).
pub fn lang_flag(args: &[String]) -> Option<Locale> {
    let mut it = args.iter().skip(1);
    while let Some(a) = it.next() {
        if let Some(v) = a.strip_prefix("--lang=") {
            return Locale::parse(v);
        }
        if a == "--lang" {
            return it.next().and_then(|v| Locale::parse(v));
        }
        if a == "--" {
            break;
        }
    }
    None
}

/// Headings, template and help flag in the language; in Spanish, also each about and each help.
/// `-h` stays as a value (the old parser only reserved `--`), and help is `--help`.
pub fn locate(cmd: Command, locale: Locale) -> Command {
    let template = locale.pick(
        "{about-with-newline}\nUsage: {usage}\n\n{all-args}{after-help}",
        "{about-with-newline}\nUso: {usage}\n\n{all-args}{after-help}",
    );
    let mut cmd = cmd
        .help_template(template)
        .subcommand_help_heading(locale.pick("Commands", "Comandos"))
        .disable_help_flag(true)
        .disable_help_subcommand(true)
        .mut_args(|a| {
            let title = match (a.is_positional(), locale) {
                (true, Locale::En) => "Arguments",
                (true, Locale::Es) => "Argumentos",
                (false, Locale::En) => "Options",
                (false, Locale::Es) => "Opciones",
            };
            let a = a.help_heading(title);
            match a
                .get_help()
                .map(ToString::to_string)
                .as_deref()
                .and_then(spanish)
            {
                Some(es) if locale == Locale::Es => a.help(es),
                _ => a,
            }
        })
        .arg(
            Arg::new("help")
                .long("help")
                .action(ArgAction::Help)
                .help(locale.pick("Shows this help", "Muestra esta ayuda"))
                .help_heading(locale.pick("Options", "Opciones")),
        );
    if locale == Locale::Es
        && let Some(es) = cmd
            .get_about()
            .map(ToString::to_string)
            .as_deref()
            .and_then(spanish)
    {
        cmd = cmd.about(es);
    }
    cmd.mut_subcommands(|c| locate(c, locale))
}
