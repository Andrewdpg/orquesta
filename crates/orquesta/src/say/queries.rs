//! What the read-only queries (`state`, `pending`, `activity`, `changes`, `decisions`) and the
//! preparation commands say, one enum per command so that no `text` grows past the lint's limit.

use orquesta_core::Locale;

fn runs_word(n: usize, locale: Locale) -> &'static str {
    match (n == 1, locale) {
        (true, Locale::En) => "run",
        (false, Locale::En) => "runs",
        (true, Locale::Es) => "corrida",
        (false, Locale::Es) => "corridas",
    }
}

/// The words that say whether an agent finished.
pub fn agent_word(ready: bool, locale: Locale) -> &'static str {
    if ready {
        locale.pick("ready", "listo")
    } else {
        locale.pick("running", "corriendo")
    }
}

/// `orquesta state`.
#[derive(Debug, Clone, Copy)]
pub enum State {
    Summary {
        runs: usize,
        usd: f64,
        no_data: usize,
        seconds: u64,
        rejections: usize,
        cap: Option<f64>,
    },
    Baselines,
    NoActivity {
        seconds: u64,
    },
    NotStarted,
    Agent {
        events: usize,
        tools: usize,
        seconds: u64,
        errors: usize,
    },
}

impl State {
    pub fn text(&self, locale: Locale) -> String {
        match *self {
            Self::Summary {
                runs,
                usd,
                no_data,
                seconds,
                rejections,
                cap,
            } => {
                let word = runs_word(runs, locale);
                let left = cap.map_or_else(String::new, |cap| {
                    let left = (cap - usd).max(0.0);
                    locale.pick(
                        format!(" (US${left:.2} left of the US${cap:.2} cap)"),
                        format!(" (quedan US${left:.2} del tope de US${cap:.2})"),
                    )
                });
                let missing = if no_data > 0 {
                    locale.pick(
                        format!(" ({no_data} no data)"),
                        format!(" ({no_data} sin dato)"),
                    )
                } else {
                    String::new()
                };
                let rejected = if rejections > 0 {
                    locale.pick(
                        format!(" · ⚠ {rejections} rejections"),
                        format!(" · ⚠ {rejections} rechazos"),
                    )
                } else {
                    String::new()
                };
                format!("{runs} {word} · US${usd:.2}{left}{missing} · {seconds}s{rejected}")
            }
            Self::Baselines => locale.pick("  baselines ", "  bases     ").into(),
            Self::NoActivity { seconds } => locale.pick(
                format!("no activity for {seconds}s"),
                format!("sin actividad hace {seconds}s"),
            ),
            Self::NotStarted => locale.pick("not started", "sin arrancar").into(),
            Self::Agent {
                events,
                tools,
                seconds,
                errors,
            } => {
                let failed = if errors > 0 {
                    locale.pick(
                        format!(" · ⚠ {errors} errors"),
                        format!(" · ⚠ {errors} errores"),
                    )
                } else {
                    String::new()
                };
                locale.pick(
                    format!("{events} events  {tools} tools  {seconds}s ago{failed}"),
                    format!("{events} eventos  {tools} tools  hace {seconds}s{failed}"),
                )
            }
        }
    }

    /// The label before the last thing an agent did.
    pub fn last(locale: Locale) -> &'static str {
        locale.pick("last:", "último:")
    }
}

/// `orquesta pending`.
#[derive(Debug, Clone, Copy)]
pub enum Pending {
    Nothing,
    Why,
    LookAt,
    Consequence,
    Command,
    Or,
}

impl Pending {
    pub fn text(&self, locale: Locale) -> &'static str {
        match self {
            Self::Nothing => locale.pick(
                "nothing is waiting for a decision",
                "no hay nada esperando una decisión",
            ),
            Self::Why => locale.pick("  why        ", "  por qué    "),
            Self::LookAt => locale.pick("  look at    ", "  mira       "),
            Self::Consequence => locale.pick("  result     ", "  qué pasa   "),
            Self::Command => locale.pick("  command    ", "  comando    "),
            Self::Or => locale.pick("  or         ", "  o          "),
        }
    }
}

/// `orquesta activity`.
#[derive(Debug, Clone, Copy)]
pub enum Activity<'a> {
    Nothing,
    Header {
        job: &'a str,
        step_number: usize,
        total: &'a str,
        step: &'a str,
        amount: &'a str,
        agents: &'a str,
        paused: &'a str,
    },
    Agents {
        ready: usize,
        total: usize,
    },
    Paused,
    Ran,
    Grew,
}

impl Activity<'_> {
    pub fn text(&self, locale: Locale) -> String {
        match *self {
            Self::Nothing => locale
                .pick("no step is running", "no hay ningún paso corriendo")
                .into(),
            Self::Header {
                job,
                step_number,
                total,
                step,
                amount,
                agents,
                paused,
            } => locale.pick(
                format!("{job} · step {step_number}{total}: {step} · {amount}{agents}{paused}"),
                format!("{job} · paso {step_number}{total}: {step} · {amount}{agents}{paused}"),
            ),
            Self::Agents { ready, total } => locale.pick(
                format!(" · {ready}/{total} agents"),
                format!(" · {ready}/{total} agentes"),
            ),
            Self::Paused => locale.pick(" · paused", " · pausada").into(),
            Self::Ran => locale.pick("ran       ", "corrió    ").into(),
            Self::Grew => locale.pick("  grew      ", "  creció    ").into(),
        }
    }
}

/// `orquesta changes`.
#[derive(Debug, Clone, Copy)]
pub enum Changes<'a> {
    None { job: &'a str },
    Message { step: &'a str, by_agent: bool },
    Pending,
    NothingToCommit,
    AlreadyCommitted { count: usize },
}

impl Changes<'_> {
    pub fn text(&self, locale: Locale) -> String {
        match *self {
            Self::None { job } => locale.pick(
                format!("`{job}` has no recorded changes"),
                format!("`{job}` no tiene cambios registrados"),
            ),
            Self::Message { step, by_agent } => {
                let who = if by_agent {
                    ""
                } else {
                    locale.pick(" (suggested by orquesta)", " (sugerido por orquesta)")
                };
                locale.pick(
                    format!("  message {step}{who}:"),
                    format!("  mensaje {step}{who}:"),
                )
            }
            Self::Pending => locale.pick("  pending ", "  falta   ").into(),
            Self::NothingToCommit => locale
                .pick("  nothing to commit", "  nada que commitear")
                .into(),
            Self::AlreadyCommitted { count } => locale.pick(
                format!("  {count} already committed"),
                format!("  {count} ya commiteados"),
            ),
        }
    }
}

/// `orquesta decisions`.
#[derive(Debug, Clone, Copy)]
pub enum Decisions<'a> {
    None { job: &'a str },
    MarksNotFound { reason: &'a str },
    Question,
    From,
    Decision,
    Mark,
}

impl Decisions<'_> {
    pub fn text(&self, locale: Locale) -> String {
        match *self {
            Self::None { job } => locale.pick(
                format!("`{job}` has no decisions"),
                format!("`{job}` no tiene decisiones"),
            ),
            Self::MarksNotFound { reason } => locale.pick(
                format!("notice: could not search the code for marks: {reason}"),
                format!("notice: no se pudieron buscar las marcas en el código: {reason}"),
            ),
            Self::Question => locale.pick("  question  ", "  pregunta  ").into(),
            Self::From => locale.pick("  from      ", "  de        ").into(),
            Self::Decision => locale.pick("  decision  ", "  decisión  ").into(),
            Self::Mark => locale.pick("  mark      ", "  marca     ").into(),
        }
    }
}

/// The word for a decision's state, in the language of whoever lists it.
pub fn mark_word(mark: orquesta_domain::decisions::Mark, locale: Locale) -> &'static str {
    use orquesta_domain::decisions::Mark;
    match mark {
        Mark::Open => locale.pick("open", "abierta"),
        Mark::Answered => locale.pick("answered", "respondida"),
        Mark::Assumption => locale.pick("assumption", "supuesto"),
        Mark::Delegated => locale.pick("delegated", "delegada"),
        Mark::Researched => locale.pick("researched", "investigada"),
        Mark::OutOfScope => locale.pick("out of scope", "fuera de alcance"),
    }
}

/// The word for a question's level, in the language of whoever lists it.
pub fn level_word(level: orquesta_domain::decisions::Level, locale: Locale) -> &'static str {
    use orquesta_domain::decisions::Level;
    match level {
        Level::Short => locale.pick("short", "corta"),
        Level::Partial => locale.pick("partial", "parcial"),
        Level::Free => locale.pick("free", "libre"),
    }
}

/// What a service command did to one service.
#[derive(Debug, Clone, Copy)]
pub enum ServiceAction {
    Up,
    Down,
    Restore,
}

/// `orquesta prepare accept` and `orquesta services`.
#[derive(Debug, Clone, Copy)]
pub enum Prepare<'a> {
    AlreadyAccepted,
    WhatTheHostWouldDo,
    Service {
        name: &'a str,
        action: ServiceAction,
    },
}

impl Prepare<'_> {
    pub fn text(&self, locale: Locale) -> String {
        match *self {
            Self::AlreadyAccepted => locale
                .pick(
                    "ok: the preparation is already accepted",
                    "ok: la preparación ya está aceptada",
                )
                .into(),
            Self::WhatTheHostWouldDo => locale
                .pick(
                    "This is what the host would build or expose. If it is fine, run `orquesta prepare accept --yes`.",
                    "Esto es lo que el host construiría o expondría. Si está bien, corre `orquesta prepare accept --yes`.",
                )
                .into(),
            Self::Service { name, action } => {
                let word = match action {
                    ServiceAction::Up => locale.pick("started", "levantado"),
                    ServiceAction::Down => locale.pick("stopped", "bajado"),
                    ServiceAction::Restore => locale.pick("restored", "restaurado"),
                };
                format!("ok: {name} {word}")
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn spanish_decision_words_are_said_in_each_language() {
        use orquesta_domain::decisions::{Level, Mark};
        assert_eq!(super::mark_word(Mark::Answered, Locale::En), "answered");
        assert_eq!(super::mark_word(Mark::Answered, Locale::Es), "respondida");
        assert_eq!(super::level_word(Level::Free, Locale::En), "free");
        assert_eq!(super::level_word(Level::Free, Locale::Es), "libre");
    }

    use super::*;

    /// Each message in both languages, as a pair that must differ and be non-empty.
    macro_rules! both {
        ($($m:expr),* $(,)?) => {
            [$(($m.text(Locale::En).to_string(), $m.text(Locale::Es).to_string())),*]
        };
    }

    fn check(pairs: &[(String, String)]) {
        for (en, es) in pairs {
            assert!(!en.is_empty() && !es.is_empty(), "{en} / {es}");
            assert_ne!(en, es);
        }
    }

    #[test]
    fn state_and_activity_speak_both_languages() {
        check(&both![
            State::Summary {
                runs: 1,
                usd: 1.0,
                no_data: 1,
                seconds: 3,
                rejections: 1,
                cap: Some(2.0)
            },
            State::Baselines,
            State::NoActivity { seconds: 4 },
            State::NotStarted,
            State::Agent {
                events: 1,
                tools: 2,
                seconds: 3,
                errors: 1
            },
            Activity::Nothing,
            Activity::Header {
                job: "j",
                step_number: 1,
                total: "/2",
                step: "s",
                amount: "a",
                agents: "",
                paused: ""
            },
            Activity::Agents { ready: 1, total: 2 },
            Activity::Paused,
            Activity::Ran,
            Activity::Grew,
        ]);
    }

    #[test]
    fn pending_changes_decisions_and_prepare_speak_both_languages() {
        check(&both![
            Pending::Nothing,
            Pending::Why,
            Pending::LookAt,
            Pending::Consequence,
            Pending::Command,
            Pending::Or,
            Changes::None { job: "j" },
            Changes::Message {
                step: "s",
                by_agent: false
            },
            Changes::Pending,
            Changes::NothingToCommit,
            Changes::AlreadyCommitted { count: 2 },
            Decisions::None { job: "j" },
            Decisions::MarksNotFound { reason: "r" },
            Decisions::Question,
            Decisions::From,
            Decisions::Decision,
            Decisions::Mark,
            Prepare::AlreadyAccepted,
            Prepare::WhatTheHostWouldDo,
            Prepare::Service {
                name: "n",
                action: ServiceAction::Up
            },
        ]);
    }

    #[test]
    fn spanish_the_runs_agree_in_number() {
        let one = State::Summary {
            runs: 1,
            usd: 0.0,
            no_data: 0,
            seconds: 0,
            rejections: 0,
            cap: None,
        };
        assert!(one.text(Locale::Es).starts_with("1 corrida ·"));
        assert!(one.text(Locale::En).starts_with("1 run ·"));
        let capped = State::Summary {
            runs: 1,
            usd: 1.7,
            no_data: 0,
            seconds: 0,
            rejections: 0,
            cap: Some(2.0),
        };
        assert!(
            capped
                .text(Locale::En)
                .contains("US$0.30 left of the US$2.00 cap")
        );
        assert!(
            capped
                .text(Locale::Es)
                .contains("quedan US$0.30 del tope de US$2.00")
        );
    }
}
