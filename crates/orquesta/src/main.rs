//! orquesta's deterministic gates. The rest of v1 (Claw, compiler, DSL) was left at the tag
//! `v1-claw`.

use orquesta::{cli, commands, help};
use orquesta_core::{Discard, Discardable};

use clap::{CommandFactory, FromArgMatches};

fn main() {
    // `LANG` is read here, at the edge: the rest of orquesta never reads the environment for it.
    // The help is built before `clap` parses, so `--lang` is looked for in the raw arguments.
    let args: Vec<String> = std::env::args().collect();
    let locale = orquesta_core::Locale::detect(
        help::lang_flag(&args),
        orquesta_env::config::language(),
        std::env::var("LANG").discard(Discard::Accessory).as_deref(),
    );
    let matches = help::locate(cli::Cli::command(), locale).get_matches();
    let cli = match cli::Cli::from_arg_matches(&matches) {
        Ok(cli) => cli,
        Err(e) => e.exit(),
    };
    let code = match commands::execute(cli, locale) {
        Ok(output) => output.code,
        Err(e) => {
            let (code, message) = e.output(locale);
            eprintln!("{message}");
            code
        }
    };
    std::process::exit(code);
}
