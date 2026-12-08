//! What the CLI says to the person, in their language. Every message is a variant of `Say` with its
//! data; `text(locale)` picks the language with `Locale::pick`, so a message that lacks one of them
//! does not compile. The prefixes that scripts read (`ok:`, `notice:`) are the same in both.

pub mod config;
pub mod queries;

use orquesta_core::Locale;
use orquesta_domain::decisions::Effect;

/// What a step is called in a report line.
#[derive(Debug, Clone, Copy)]
pub enum Label<'a> {
    /// A step that has its own name in both languages (`author`, `review`, `follow-up`).
    Role(&'a str),
    Fix,
    Research,
    PreparationProposal,
}

impl Label<'_> {
    pub fn text(&self, locale: Locale) -> String {
        match self {
            Self::Role(name) => (*name).to_string(),
            Self::Fix => locale.pick("fix", "corrección").into(),
            Self::Research => locale.pick("research", "investigación").into(),
            Self::PreparationProposal => locale
                .pick("preparation proposal", "propuesta de preparación")
                .into(),
        }
    }
}

/// What the client says while it talks to the server.
#[derive(Debug, Clone, Copy)]
pub enum Notice<'a> {
    ServerRunning,
    Recovered { list: &'a str },
    OnServer { id: &'a str },
    WorktreeInNoWorkspace,
    ServerStarted { pid: u32, log: &'a str },
    Baseline { text: &'a str },
}

impl Notice<'_> {
    pub fn text(&self, locale: Locale) -> String {
        match *self {
            Self::ServerRunning => locale.pick(
                "notice: a server is running; the command goes to it and not to this process"
                    .into(),
                "notice: hay un servidor corriendo; el comando va a ése y no a este proceso".into(),
            ),
            Self::Recovered { list } => locale.pick(
                format!("notice: recovered at startup (their process had died): {list}"),
                format!("notice: recuperados al arrancar (su proceso había muerto): {list}"),
            ),
            Self::OnServer { id } => locale.pick(
                format!(
                    "on the server: operation {id} (Ctrl+C detaches; the operation keeps running)"
                ),
                format!("en el servidor: operación {id} (Ctrl+C desengancha; la operación sigue)"),
            ),
            Self::Baseline { text } => format!("notice: {text}"),
            Self::ServerStarted { pid, log } => locale.pick(
                format!("server started, pid {pid} (log at {log})"),
                format!("servidor iniciado, pid {pid} (log en {log})"),
            ),
            Self::WorktreeInNoWorkspace => locale.pick(
                "notice: no open workspace declares this project, so the worktree is in none; open the workspace with `orquesta ui` and add it there".into(),
                "notice: ningún workspace abierto declara este proyecto, así que el worktree no está en ninguno; abre el workspace con `orquesta ui` y agrégalo ahí".into(),
            ),
        }
    }
}

/// The one line a command ends with.
#[derive(Debug, Clone, Copy)]
pub enum Done<'a> {
    ModuleSet {
        job: &'a str,
        module: &'a str,
    },
    ModuleCleared {
        job: &'a str,
    },
    ScopeSet {
        job: &'a str,
    },
    ScopeAdopted {
        job: &'a str,
        questions: usize,
    },
    ScopeAcked {
        job: &'a str,
        steps: usize,
    },
    RoundsGranted {
        job: &'a str,
        extra: u32,
    },
    BaseAccepted {
        job: &'a str,
        check: &'a str,
        revoked: bool,
    },
    Proposed {
        job: &'a str,
        edit: &'a str,
    },
    PlanEdited {
        job: &'a str,
    },
    PlanUnchanged {
        job: &'a str,
    },
    PreparationAccepted,
    RejectRecorded {
        job: &'a str,
    },
    Closed {
        job: &'a str,
    },
    Reopened {
        job: &'a str,
    },
    Linked {
        job: &'a str,
        parts: &'a str,
    },
    BaseKept {
        job: &'a str,
        parts: &'a str,
    },
    Approved {
        job: &'a str,
    },
    ReadyToRun {
        job: &'a str,
    },
    WorktreeCreated {
        root: &'a str,
        id: &'a str,
    },
}

/// The line of `close` and `reopen`.
fn ended(locale: Locale, job: &str, reopened: bool) -> String {
    if reopened {
        locale.pick(
            format!("ok: `{job}` reopened"),
            format!("ok: `{job}` reabierto"),
        )
    } else {
        locale.pick(
            format!("ok: `{job}` closed"),
            format!("ok: `{job}` cerrado"),
        )
    }
}

impl Done<'_> {
    pub fn text(&self, locale: Locale) -> String {
        match *self {
            Self::ModuleSet { job, module } => locale.pick(
                format!("ok: `{job}` is now in the module {module}"),
                format!("ok: `{job}` quedó en el módulo {module}"),
            ),
            Self::ModuleCleared { job } => locale.pick(
                format!("ok: `{job}` has no module now"),
                format!("ok: `{job}` quedó sin módulo"),
            ),
            Self::ScopeSet { job } => locale.pick(
                format!("ok: `{job}` scope updated"),
                format!("ok: alcance de `{job}` actualizado"),
            ),
            Self::ScopeAdopted { job, questions } => locale.pick(
                format!("ok: `{job}` scope updated; {questions} question(s) listed as out of scope"),
                format!("ok: alcance de `{job}` actualizado; {questions} pregunta(s) marcadas fuera de alcance"),
            ),
            Self::ScopeAcked { job, steps } => locale.pick(
                format!("ok: `{job}` kept {steps} step(s) as they are"),
                format!("ok: `{job}` mantuvo {steps} paso(s) tal como están"),
            ),
            Self::RoundsGranted { job, extra } => locale.pick(
                format!("ok: `{job}` may run {extra} more reviews"),
                format!("ok: `{job}` puede hacer {extra} revisiones más"),
            ),
            Self::BaseAccepted { job, check, revoked: false } => locale.pick(
                format!("ok: `{job}` accepts the red of `{check}`; it is not judged"),
                format!("ok: `{job}` acepta el rojo de `{check}`; no se juzga"),
            ),
            Self::BaseAccepted { job, check, revoked: true } => locale.pick(
                format!("ok: `{job}` judges `{check}` again"),
                format!("ok: `{job}` vuelve a juzgar `{check}`"),
            ),
            Self::Proposed { job, edit } => locale.pick(
                format!("ok: `{job}` proposed; edit it with {edit} if you want and approve it with `orquesta approve {job}`"),
                format!("ok: `{job}` propuesto; edítalo con {edit} si quieres y apruébalo con `orquesta approve {job}`"),
            ),
            Self::PlanEdited { job } => locale.pick(
                format!("ok: plan of `{job}` edited"),
                format!("ok: plan de `{job}` editado"),
            ),
            Self::PlanUnchanged { job } => locale.pick(
                format!("ok: `{job}` unchanged"),
                format!("ok: `{job}` sin cambios"),
            ),
            Self::PreparationAccepted => locale.pick(
                "ok: preparation accepted".into(),
                "ok: preparación aceptada".into(),
            ),
            Self::RejectRecorded { job } => locale.pick(
                format!("ok: rejection of `{job}` recorded"),
                format!("ok: rechazo de `{job}` registrado"),
            ),
            Self::Closed { job } => ended(locale, job, false),
            Self::Reopened { job } => ended(locale, job, true),
            Self::Linked { job, parts } => locale.pick(
                format!("ok: `{job}` is now part of {parts}"),
                format!("ok: `{job}` parte ahora de {parts}"),
            ),
            Self::BaseKept { job, parts } => locale.pick(
                format!("ok: `{job}` keeps its base; {parts} taken as seen"),
                format!("ok: `{job}` conserva su base; {parts} quedó como visto"),
            ),
            Self::Approved { job } => locale.pick(
                format!("ok: `{job}` approved"),
                format!("ok: `{job}` aprobado"),
            ),
            Self::ReadyToRun { job } => locale.pick(
                format!("ok: `{job}`: the combination is ready to run"),
                format!("ok: `{job}`: la combinación quedó lista para correr"),
            ),
            Self::WorktreeCreated { root, id } => locale.pick(
                format!("ok: worktree created at {root} (project {id})"),
                format!("ok: worktree creado en {root} (proyecto {id})"),
            ),
        }
    }
}

/// What a command left for the person to look at.
#[derive(Debug, Clone, Copy)]
pub enum Left<'a> {
    LeftProposal { job: &'a str, edit: &'a str },
    AddedSteps { job: &'a str, edit: &'a str },
    PreparationProposalLeft { job: &'a str },
    ReviewAt { path: &'a str },
    PreparationBaselines { text: &'a str },
    RanAll { job: &'a str },
    PauseRequested { job: &'a str },
    ResumeWith { job: &'a str, path: &'a str },
}

impl Left<'_> {
    pub fn text(&self, locale: Locale) -> String {
        match *self {
            Self::LeftProposal { job, edit } => locale.pick(
                format!("ok: `{job}` left its proposal; look at it or edit it with {edit} and approve it with `orquesta approve {job}`"),
                format!("ok: `{job}` dejó su propuesta; mírala o edítala con {edit} y apruébala con `orquesta approve {job}`"),
            ),
            Self::AddedSteps { job, edit } => locale.pick(
                format!("ok: `{job}` left the proposal with the new steps; look at it or edit it with {edit} and approve it with `orquesta approve {job}`"),
                format!("ok: `{job}` dejó la propuesta con los pasos nuevos; mírala o edítala con {edit} y apruébala con `orquesta approve {job}`"),
            ),
            Self::PreparationProposalLeft { job } => locale.pick(
                format!("ok: `{job}` left the proposal; review it and save it from the Preparation section"),
                format!("ok: `{job}` dejó la propuesta; revísala y guárdala desde la sección Preparación"),
            ),
            Self::ReviewAt { path } => locale.pick(
                format!("review at {path}"),
                format!("revisión en {path}"),
            ),
            Self::PreparationBaselines { text } => locale.pick(
                format!("preparation: {text}"),
                format!("preparación: {text}"),
            ),
            Self::RanAll { job } => locale.pick(
                format!("ok: `{job}` ran all its steps; the job still has to be approved"),
                format!("ok: `{job}` corrió todos sus pasos; falta aprobar la tarea"),
            ),
            Self::PauseRequested { job } => locale.pick(
                format!("ok: pause requested for `{job}`: no new agents are launched and those in flight finish"),
                format!("ok: pausa pedida para `{job}`: no se lanzan agentes nuevos y los que están en vuelo terminan"),
            ),
            Self::ResumeWith { job, path } => locale.pick(
                format!("resume with `orquesta resume {job}` (requested in {path})"),
                format!("reanuda con `orquesta resume {job}` (pedido en {path})"),
            ),
        }
    }
}

/// What to do next, and the baselines after a check.
#[derive(Debug, Clone, Copy)]
pub enum After<'a> {
    NextRun {
        job: &'a str,
    },
    NextResearch {
        job: &'a str,
        question: &'a str,
    },
    NextCatchUp {
        job: &'a str,
    },
    NextFix {
        job: &'a str,
        question: &'a str,
    },
    NextPending {
        job: &'a str,
    },
    EffectIs {
        effect: Effect,
    },
    /// Why a decision with no effect runs nothing.
    NoEffectWhy,
    BasesPass {
        job: &'a str,
    },
    BasesNot {
        job: &'a str,
        text: &'a str,
    },
}

impl After<'_> {
    pub fn text(&self, locale: Locale) -> String {
        match *self {
            Self::NextRun { job } => locale.pick(
                format!("continue with `orquesta run {job}`"),
                format!("sigue con `orquesta run {job}`"),
            ),
            Self::NextResearch { job, question } => locale.pick(
                format!("continue with `orquesta research {job} {question}`"),
                format!("sigue con `orquesta research {job} {question}`"),
            ),
            Self::NextCatchUp { job } => locale.pick(
                format!("continue with `orquesta catch-up {job}`"),
                format!("sigue con `orquesta catch-up {job}`"),
            ),
            Self::NextFix { job, question } => locale.pick(
                format!("continue with `orquesta fix {job} --decision {question}`"),
                format!("sigue con `orquesta fix {job} --decision {question}`"),
            ),
            Self::NextPending { job } => locale.pick(
                format!("look at `orquesta pending` for the next step of `{job}`"),
                format!("mira `orquesta pending` para el paso que sigue de `{job}`"),
            ),
            Self::EffectIs { effect } => locale.pick(
                format!(
                    "effect: {}",
                    orquesta_presentation::cli_text::effect_name(effect, locale)
                ),
                format!(
                    "efecto: {}",
                    orquesta_presentation::cli_text::effect_name(effect, locale)
                ),
            ),
            Self::NoEffectWhy => locale.pick(
                "nothing to rerun: `--block` only sets the question's blocking level, and an answer equal to the one already recorded changes nothing".to_string(),
                "nada que repetir: `--block` solo fija el nivel de bloqueo de la pregunta, y una respuesta igual a la ya registrada no cambia nada".to_string(),
            ),
            Self::BasesPass { job } => locale.pick(
                format!("ok: baselines of `{job}`: pass"),
                format!("ok: bases de `{job}`: pasan"),
            ),
            Self::BasesNot { job, text } => locale.pick(
                format!("baselines of `{job}`: {text}"),
                format!("bases de `{job}`: {text}"),
            ),
        }
    }
}

/// A line of a run report.
#[derive(Debug, Clone, Copy)]
pub enum Line<'a> {
    ReportLine {
        prefix: &'a str,
        step: &'a str,
        cost: &'a str,
        seconds: u64,
        session: &'a str,
    },
    Wrote {
        file: &'a str,
    },
    MessageLine {
        text: &'a str,
    },
    BasesLine {
        text: &'a str,
    },
    RejectedPermissions {
        count: usize,
    },
    Note {
        text: &'a str,
    },
    JourneyCreated {
        template: &'a str,
    },
    JourneyDegraded {
        job: &'a str,
        asked: &'a str,
        used: &'a str,
    },
    JourneyIn {
        root: &'a str,
    },
}

impl Line<'_> {
    pub fn text(&self, locale: Locale) -> String {
        match *self {
            Self::ReportLine {
                prefix,
                step,
                cost,
                seconds,
                session,
            } => locale.pick(
                format!("{prefix}: {step} · {cost} · {seconds}s · session {session}"),
                format!("{prefix}: {step} · {cost} · {seconds}s · sesión {session}"),
            ),
            Self::Wrote { file } => {
                locale.pick(format!("  wrote     {file}"), format!("  escribió  {file}"))
            }
            Self::MessageLine { text } => {
                locale.pick(format!("  message   {text}"), format!("  mensaje   {text}"))
            }
            Self::BasesLine { text } => {
                locale.pick(format!("  baselines {text}"), format!("  bases     {text}"))
            }
            Self::Note { text } => format!("note: {text}"),
            Self::JourneyCreated { template } => locale.pick(
                format!("ok: journey `{template}` created; approve and run each job in order"),
                format!("ok: recorrido `{template}` creado; aprueba y corre cada tarea en orden"),
            ),
            Self::JourneyDegraded { job, asked, used } => locale.pick(
                format!("  `{job}`: `{asked}` needs tests and this project declares no checks to verify with, so it started as `{used}`"),
                format!("  `{job}`: `{asked}` necesita pruebas y este proyecto no declara verificaciones, así que empezó como `{used}`"),
            ),
            Self::JourneyIn { root } => locale.pick(format!("  in {root}"), format!("  en {root}")),
            Self::RejectedPermissions { count } => locale.pick(
                format!("attention: {count} rejected permissions; the next step asks for --seen:"),
                format!("atención: {count} permisos rechazados; el paso siguiente pide --seen:"),
            ),
        }
    }
}

/// The pieces of the cost line of a report.
#[derive(Debug, Clone, Copy)]
pub enum Cost {
    NoData,
    ThisRun { usd: f64 },
    Session { usd: f64 },
    IncludesEarlier { runs: usize },
    JobTotal { usd: f64, runs: usize },
    IncludesNoData { runs: usize },
}

impl Cost {
    pub fn text(&self, locale: Locale) -> String {
        let plural = |n: usize| n != 1;
        match *self {
            Self::NoData => locale.pick("no cost data", "sin dato de costo").into(),
            Self::ThisRun { usd } => locale.pick(
                format!("US${usd:.2} this run"),
                format!("US${usd:.2} esta corrida"),
            ),
            Self::Session { usd } => locale.pick(
                format!(" · US${usd:.2} the session"),
                format!(" · US${usd:.2} la sesión"),
            ),
            Self::IncludesEarlier { runs } => locale.pick(
                format!(
                    " · includes {runs} earlier {} without cost data",
                    if plural(runs) { "runs" } else { "run" }
                ),
                format!(
                    " · incluye {runs} {} anterior{} sin dato de costo",
                    if plural(runs) { "corridas" } else { "corrida" },
                    if plural(runs) { "es" } else { "" }
                ),
            ),
            Self::JobTotal { usd, runs } => locale.pick(
                format!(
                    " · US${usd:.2} the job ({runs} {})",
                    if plural(runs) { "runs" } else { "run" }
                ),
                format!(
                    " · US${usd:.2} la tarea ({runs} {})",
                    if plural(runs) { "corridas" } else { "corrida" }
                ),
            ),
            Self::IncludesNoData { runs } => locale.pick(
                format!(
                    " · includes {runs} {} without cost data",
                    if plural(runs) { "runs" } else { "run" }
                ),
                format!(
                    " · incluye {runs} {} sin dato de costo",
                    if plural(runs) { "corridas" } else { "corrida" }
                ),
            ),
        }
    }
}

/// The label of a report line: where the non-zero code comes from.
pub fn report_prefix(code: i32, rejections: usize, locale: Locale) -> &'static str {
    if code == 0 {
        "ok"
    } else if rejections == 0 {
        locale.pick("attention", "atención")
    } else {
        locale.pick("rejections", "rechazos")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each message in both languages, as a pair.
    macro_rules! both {
        ($($m:expr),* $(,)?) => {
            [$(($m.text(Locale::En), $m.text(Locale::Es))),*]
        };
    }

    /// Both languages say something, and the scripts' prefixes do not change with the language.
    fn check(pairs: &[(String, String)]) {
        for (en, es) in pairs {
            assert!(!en.is_empty() && !es.is_empty(), "{en} / {es}");
            for prefix in ["ok:", "notice:"] {
                assert_eq!(
                    en.starts_with(prefix),
                    es.starts_with(prefix),
                    "{en} / {es}"
                );
            }
        }
    }

    #[test]
    fn spanish_the_client_and_the_end_of_a_command_speak_both_languages() {
        let (job, edit) = ("j1", "e");
        check(&both![
            Notice::ServerRunning,
            Notice::Recovered { list: "j1" },
            Notice::OnServer { id: "op" },
            Notice::WorktreeInNoWorkspace,
            Done::ModuleSet { job, module: "m" },
            Done::ModuleCleared { job },
            Done::ScopeSet { job },
            Done::ScopeAdopted { job, questions: 1 },
            Done::ScopeAcked { job, steps: 1 },
            Done::Proposed { job, edit },
            Done::PlanEdited { job },
            Done::PlanUnchanged { job },
            Done::PreparationAccepted,
            Done::RejectRecorded { job },
            Done::Closed { job },
            Done::Reopened { job },
            Done::Linked { job, parts: "a, b" },
            Done::BaseKept { job, parts: "a" },
            Done::Approved { job },
            Done::ReadyToRun { job },
            Done::WorktreeCreated { root: "r", id: "i" },
            Left::LeftProposal { job, edit },
            Left::AddedSteps { job, edit },
            Left::PreparationProposalLeft { job },
            Left::ReviewAt { path: "p" },
            Left::PreparationBaselines { text: "t" },
            Left::RanAll { job },
            Left::PauseRequested { job },
            Left::ResumeWith { job, path: "p" },
        ]);
        assert_ne!(
            Done::PreparationAccepted.text(Locale::En),
            Done::PreparationAccepted.text(Locale::Es)
        );
    }

    #[test]
    fn spanish_what_comes_next_and_the_report_speak_both_languages() {
        let (job, question) = ("j1", "Q-1");
        check(&both![
            After::NextRun { job },
            After::NextResearch { job, question },
            After::NextCatchUp { job },
            After::NextFix { job, question },
            After::NextPending { job },
            After::EffectIs {
                effect: Effect::Fix
            },
            After::NoEffectWhy,
            After::BasesPass { job },
            After::BasesNot { job, text: "t" },
            Line::ReportLine {
                prefix: "ok",
                step: "s",
                cost: "c",
                seconds: 3,
                session: "x"
            },
            Line::Wrote { file: "f" },
            Line::MessageLine { text: "t" },
            Line::BasesLine { text: "t" },
            Line::Note { text: "t" },
            Line::JourneyCreated { template: "t" },
            Line::JourneyDegraded {
                job: "j",
                asked: "a",
                used: "u"
            },
            Line::JourneyIn { root: "r" },
            Line::RejectedPermissions { count: 2 },
        ]);
        assert!(
            Cost::JobTotal { usd: 1.0, runs: 2 }
                .text(Locale::Es)
                .contains("corridas")
        );
        assert!(
            Cost::JobTotal { usd: 1.0, runs: 1 }
                .text(Locale::En)
                .contains("1 run)")
        );
    }
}
