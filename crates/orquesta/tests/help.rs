//! The help of the command line in both languages: every text the derive carries in English has its
//! Spanish line in `help_es.tsv`, and the table has no line left over.

use clap::{Command, CommandFactory};
use orquesta::{cli::Cli, help};
use orquesta_core::Locale;

mod common;

/// Every about and every arg help of the tree, with the route that reaches it.
fn texts(c: &Command, route: &str, out: &mut Vec<(String, String)>) {
    if let Some(a) = c.get_about() {
        out.push((format!("{route} ::about"), a.to_string()));
    }
    for a in c.get_arguments().filter(|a| a.get_id() != "help") {
        if let Some(h) = a.get_help() {
            out.push((format!("{route} arg:{}", a.get_id()), h.to_string()));
        }
    }
    for s in c.get_subcommands() {
        texts(s, &format!("{route} {}", s.get_name()), out);
    }
}

#[test]
fn every_english_help_text_has_its_spanish_line() {
    let mut english = Vec::new();
    texts(&Cli::command(), "", &mut english);
    let missing: Vec<_> = english
        .iter()
        .filter(|(_, t)| help::spanish(t).is_none())
        .collect();
    assert!(missing.is_empty(), "no Spanish line for: {missing:#?}");
}

#[test]
fn the_spanish_tree_has_no_english_help_left() {
    let mut english = Vec::new();
    texts(&Cli::command(), "", &mut english);
    let mut spanish = Vec::new();
    texts(&help::locate(Cli::command(), Locale::Es), "", &mut spanish);
    assert_eq!(english.len(), spanish.len());
    for ((route, en), (_, es)) in english.iter().zip(&spanish) {
        assert_ne!(en, es, "{route} is still in English");
    }
}

#[test]
fn the_table_keeps_no_line_the_tree_does_not_use() {
    let mut english = Vec::new();
    texts(&Cli::command(), "", &mut english);
    for line in include_str!("../src/help_es.tsv").lines() {
        let (en, es) = line.split_once('\t').expect("English<TAB>Spanish");
        assert!(english.iter().any(|(_, t)| t == en), "stale line: {en}");
        assert!(!es.trim().is_empty(), "empty Spanish for: {en}");
    }
}

#[test]
fn spanish_the_binary_prints_the_help_in_spanish_when_asked() {
    let o = common::cli()
        .args(["--lang", "es", "run", "--help"])
        .output()
        .unwrap();
    let es = String::from_utf8_lossy(&o.stdout).to_string();
    assert!(
        es.contains("Opciones") && es.contains("Cuántos agentes corren a la vez"),
        "{es}"
    );
}

#[test]
fn the_binary_prints_the_help_in_the_language_that_asks() {
    let run = |args: &[&str]| {
        let o = common::cli().args(args).output().unwrap();
        String::from_utf8_lossy(&o.stdout).to_string()
    };
    let en = run(&["--lang", "en", "run", "--help"]);
    assert!(
        en.contains("Options") && en.contains("How many agents run at once"),
        "{en}"
    );
    let en = run(&["run", "--lang=en", "--help"]);
    assert!(en.contains("Usage:"), "{en}");
}

#[test]
fn lang_is_read_from_the_raw_arguments() {
    let args = |a: &[&str]| a.iter().map(ToString::to_string).collect::<Vec<_>>();
    assert_eq!(
        help::lang_flag(&args(&["orquesta", "--lang", "es"])),
        Some(Locale::Es)
    );
    assert_eq!(
        help::lang_flag(&args(&["orquesta", "run", "--lang=en"])),
        Some(Locale::En)
    );
    assert_eq!(
        help::lang_flag(&args(&["orquesta", "--", "--lang", "es"])),
        None
    );
    assert_eq!(help::lang_flag(&args(&["orquesta", "run"])), None);
}
