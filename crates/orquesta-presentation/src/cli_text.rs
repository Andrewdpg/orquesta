//! The terminal text of a pending item. It lives here because the CLI and the server both need it,
//! and the engine does not know the CLI syntax. Each text takes the person's `Locale`; what
//! follows `orquesta` in a command is the same in both languages, only the placeholders change.

use orquesta_core::Locale;
use orquesta_domain::verb::Verb;

/// How the verb is said in one line.
pub fn title(verb: &Verb, locale: Locale) -> String {
    let q = |en: &str, es: &str, question: &str| {
        locale.pick(format!("{en} `{question}`"), format!("{es} `{question}`"))
    };
    let plain = |en: &'static str, es: &'static str| locale.pick(en, es).to_string();
    match verb {
        Verb::ApproveOutput { step } => q("approve the output of", "aprobar la salida de", step),
        Verb::RejectOutput { step } => q("reject the output of", "rechazar la salida de", step),
        Verb::Decide { question } => q("decide question", "decidir la pregunta", question),
        Verb::DecideAnswer { question } => q("answer question", "responder la pregunta", question),
        Verb::DecideDelegate { question } => {
            q("delegate question", "delegar la pregunta", question)
        }
        Verb::DecideResearch { question } => {
            q("research question", "investigar la pregunta", question)
        }
        Verb::DecideBlock { question } => {
            q("leave question", "dejar abierta la pregunta", question) + locale.pick(" open", "")
        }
        Verb::DecideAssumption { question } => q(
            "choose an assumption for",
            "elegir un supuesto para",
            question,
        ),
        Verb::Review => plain("review", "revisar"),
        Verb::Fix => plain("fix", "corregir"),
        Verb::Continue => plain("continue", "seguir"),
        Verb::ApproveCombination => plain("approve the combination", "aprobar la combinación"),
        Verb::ApproveJob => plain("approve the job", "aprobar la tarea"),
        Verb::SavePreparation => plain("save the preparation", "guardar la preparación"),
        Verb::Run => plain("run", "correr"),
        Verb::Check => plain("check the baselines", "comprobar las bases"),
        Verb::Pause => plain("pause", "pausar"),
        Verb::Close => plain("close", "cerrar"),
        Verb::Reopen => plain("reopen", "reabrir"),
        Verb::Resume => plain("resume", "reanudar"),
        Verb::RejectCombination => plain("reject the combination", "rechazar la combinación"),
        Verb::CatchUp => plain("catch up", "ponerse al día"),
        Verb::Open => plain("open", "abrir"),
        Verb::New => plain("new", "nuevo"),
        Verb::Approve => plain("approve", "aprobar"),
        Verb::Reject => plain("reject", "rechazar"),
        Verb::Add => plain("add", "sumar"),
        Verb::Module => plain("change the module", "cambiar el módulo"),
        Verb::Scope => plain("change the scope", "cambiar el alcance"),
        Verb::AdoptScope => plain("adopt the scope", "adoptar el alcance"),
        Verb::ScopeAck => plain("keep the step report", "mantener el informe del paso"),
        Verb::AcceptBase => plain("accept a red baseline", "aceptar una base en rojo"),
        Verb::Rounds => plain("give more reviews", "dar más revisiones"),
        Verb::Link => plain("link", "vincular"),
        Verb::Research => plain("research", "investigar"),
        Verb::PrepareProposal => plain("propose the preparation", "proponer la preparación"),
        Verb::PrepareTest => plain("test the preparation", "probar la preparación"),
        Verb::RecreateService => plain("recreate the service", "recrear el servicio"),
    }
}

/// What a decision came to, in a word: the one place that says it for the CLI and for the UI's operations.
pub fn effect_name(effect: orquesta_domain::decisions::Effect, locale: Locale) -> &'static str {
    use orquesta_domain::decisions::Effect;
    match effect {
        Effect::Nothing => locale.pick("nothing", "nada"),
        Effect::Continue => locale.pick("continue", "seguir"),
        Effect::Fix => locale.pick("fix", "corregir"),
        Effect::Research => locale.pick("research", "investigar"),
        Effect::Delegate => locale.pick("delegate", "delegar"),
    }
}

/// The title of the operation that the UI shows in the rail. It is not the title of the pending
/// item: a wire action such as `new` has no pending item, and its text is a verb form.
pub fn operation_title(verb: &Verb, locale: Locale) -> &'static str {
    match verb {
        Verb::New => locale.pick("launching the task", "lanzando la tarea"),
        Verb::Approve
        | Verb::ApproveCombination
        | Verb::ApproveJob
        | Verb::ApproveOutput { .. } => locale.pick("approving", "aprobando"),
        Verb::Reject | Verb::RejectCombination | Verb::RejectOutput { .. } => {
            locale.pick("rejecting", "rechazando")
        }
        Verb::Run => locale.pick("running", "corriendo"),
        Verb::Resume => locale.pick("resuming", "reanudando"),
        Verb::Review => locale.pick("reviewing", "revisando"),
        Verb::Fix => locale.pick("fixing", "corrigiendo"),
        Verb::Continue => locale.pick("continuing", "siguiendo"),
        Verb::CatchUp => locale.pick("catching up", "poniéndose al día"),
        Verb::Add => locale.pick("adding steps", "sumando pasos"),
        Verb::Module => locale.pick("changing the module", "cambiando el módulo"),
        Verb::Scope => locale.pick("changing the scope", "cambiando el alcance"),
        Verb::AdoptScope => locale.pick("adopting the scope", "adoptando el alcance"),
        Verb::ScopeAck => locale.pick("keeping the step report", "manteniendo el informe del paso"),
        Verb::AcceptBase => locale.pick("accepting the red baseline", "aceptando la base en rojo"),
        Verb::Rounds => locale.pick("giving more reviews", "dando más revisiones"),
        Verb::Link => locale.pick("linking", "vinculando"),
        Verb::Check => locale.pick("checking the baselines", "comprobando las bases"),
        Verb::Decide { .. }
        | Verb::DecideAnswer { .. }
        | Verb::DecideDelegate { .. }
        | Verb::DecideResearch { .. }
        | Verb::DecideBlock { .. }
        | Verb::DecideAssumption { .. } => {
            locale.pick("recording the decision", "registrando la decisión")
        }
        Verb::Research => locale.pick("researching the question", "investigando la pregunta"),
        Verb::Pause => locale.pick("requesting a pause", "pidiendo pausa"),
        Verb::Close => locale.pick("closing", "cerrando"),
        Verb::Reopen => locale.pick("reopening", "reabriendo"),
        Verb::SavePreparation => locale.pick("saving the preparation", "guardando la preparación"),
        Verb::PrepareProposal => {
            locale.pick("proposing the preparation", "proponiendo la preparación")
        }
        Verb::PrepareTest => locale.pick("testing the preparation", "probando la preparación"),
        Verb::RecreateService => locale.pick("recreating the service", "recreando el servicio"),
        Verb::Open => locale.pick("opening", "abriendo"),
    }
}

/// The command that would do the same from the terminal.
pub fn command(verb: &Verb, id: &str, locale: Locale) -> String {
    let text = locale.pick("<text>", "<texto>");
    let reason = locale.pick("<reason>", "<motivo>");
    match verb {
        Verb::Review => format!("orquesta review {id}"),
        Verb::Fix => format!("orquesta fix {id}"),
        Verb::Continue => format!("orquesta continue {id}"),
        Verb::ApproveCombination | Verb::ApproveOutput { .. } | Verb::ApproveJob => {
            format!("orquesta approve {id}")
        }
        Verb::SavePreparation => locale.pick(
            format!("save the preparation of `{id}` from the Preparation section of the UI"),
            format!("guarda la preparación de `{id}` desde la sección Preparación de la UI"),
        ),
        Verb::Run => format!("orquesta run {id}"),
        Verb::Check => format!("orquesta check {id}"),
        Verb::Pause => format!("orquesta pause {id} --reason \"{text}\""),
        Verb::Close => format!("orquesta close {id}"),
        Verb::Reopen => format!("orquesta reopen {id}"),
        Verb::Resume => format!("orquesta resume {id}"),
        Verb::RejectCombination | Verb::RejectOutput { .. } | Verb::Reject => {
            format!("orquesta reject {id} \"{reason}\"")
        }
        Verb::Decide { question } | Verb::DecideAnswer { question } => {
            format!("orquesta decide {id} {question} --answer \"{text}\"")
        }
        Verb::DecideDelegate { question } => {
            format!("orquesta decide {id} {question} --delegate")
        }
        Verb::DecideResearch { question } => {
            format!("orquesta decide {id} {question} --research")
        }
        Verb::DecideBlock { question } => {
            format!("orquesta decide {id} {question} --block")
        }
        Verb::DecideAssumption { question } => {
            let choice = locale.pick("<option or text>", "<opción o texto>");
            format!("orquesta decide {id} {question} --assumption \"{choice}\"")
        }
        Verb::CatchUp => format!("orquesta catch-up {id}"),
        Verb::Open => format!("orquesta open {id}"),
        Verb::New => format!("orquesta new {id} \"{}\"", locale.pick("<task>", "<tarea>")),
        Verb::Approve => format!("orquesta approve {id}"),
        Verb::Add => format!(
            "orquesta add-step {id} {}",
            locale.pick("<task>", "<tarea>")
        ),
        Verb::Module => format!(
            "orquesta module {id} {}",
            locale.pick("<module>", "<módulo>")
        ),
        Verb::Scope => format!(
            "orquesta scope {id} --in {}",
            locale.pick("<path>", "<ruta>")
        ),
        Verb::AdoptScope => format!(
            "orquesta adopt-scope {id} --in {}",
            locale.pick("<path>", "<ruta>")
        ),
        Verb::ScopeAck => format!(
            "orquesta scope-ack {id} --step {}",
            locale.pick("<step>", "<paso>")
        ),
        Verb::Rounds => format!("orquesta rounds {id} --more <n>"),
        Verb::AcceptBase => format!(
            "orquesta accept-base {id} --check {}",
            locale.pick("<check>", "<prueba>")
        ),
        Verb::Link => format!(
            "orquesta link {id} --part-of {}",
            locale.pick("<job>", "<tarea>")
        ),
        Verb::Research => format!("orquesta research {id} <Q-n>"),
        Verb::PrepareProposal => "orquesta prepare propose".into(),
        Verb::PrepareTest => "orquesta prepare test".into(),
        Verb::RecreateService => format!(
            "orquesta services recreate {}",
            locale.pick("<service>", "<servicio>")
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The old strings, frozen: the UI's JSON and `pending --json` cannot change
    /// even if the engine is reordered.
    #[test]
    fn spanish_pending_text_still_same_as_always() {
        let cases = [
            (Verb::Review, "orquesta review t"),
            (Verb::Fix, "orquesta fix t"),
            (Verb::Continue, "orquesta continue t"),
            (Verb::ApproveCombination, "orquesta approve t"),
            (
                Verb::ApproveOutput {
                    step: "author".into(),
                },
                "orquesta approve t",
            ),
            (Verb::ApproveJob, "orquesta approve t"),
            (
                Verb::SavePreparation,
                "guarda la preparación de `t` desde la sección Preparación de la UI",
            ),
            (Verb::Run, "orquesta run t"),
            (Verb::Check, "orquesta check t"),
            (Verb::Pause, "orquesta pause t --reason \"<texto>\""),
            (Verb::Close, "orquesta close t"),
            (Verb::Reopen, "orquesta reopen t"),
            (Verb::Resume, "orquesta resume t"),
            (Verb::RejectCombination, "orquesta reject t \"<motivo>\""),
            (
                Verb::RejectOutput {
                    step: "author".into(),
                },
                "orquesta reject t \"<motivo>\"",
            ),
            (
                Verb::Decide {
                    question: "Q-1".into(),
                },
                "orquesta decide t Q-1 --answer \"<texto>\"",
            ),
            (
                Verb::DecideAnswer {
                    question: "Q-1".into(),
                },
                "orquesta decide t Q-1 --answer \"<texto>\"",
            ),
            (
                Verb::DecideDelegate {
                    question: "Q-1".into(),
                },
                "orquesta decide t Q-1 --delegate",
            ),
            (
                Verb::DecideResearch {
                    question: "Q-1".into(),
                },
                "orquesta decide t Q-1 --research",
            ),
            (
                Verb::DecideBlock {
                    question: "Q-1".into(),
                },
                "orquesta decide t Q-1 --block",
            ),
            (
                Verb::DecideAssumption {
                    question: "Q-1".into(),
                },
                "orquesta decide t Q-1 --assumption \"<opción o texto>\"",
            ),
            (Verb::CatchUp, "orquesta catch-up t"),
            (Verb::Open, "orquesta open t"),
        ];
        for (verb, expected) in cases {
            assert_eq!(command(&verb, "t", Locale::Es), expected, "{verb:?}");
        }
    }

    #[test]
    fn spanish_pending_title_still_same_as_always() {
        let cases = [
            (Verb::Review, "revisar"),
            (Verb::Fix, "corregir"),
            (Verb::Continue, "seguir"),
            (Verb::ApproveCombination, "aprobar la combinación"),
            (
                Verb::ApproveOutput {
                    step: "author".into(),
                },
                "aprobar la salida de `author`",
            ),
            (Verb::ApproveJob, "aprobar la tarea"),
            (Verb::SavePreparation, "guardar la preparación"),
            (Verb::Run, "correr"),
            (Verb::Check, "comprobar las bases"),
            (Verb::Pause, "pausar"),
            (Verb::Close, "cerrar"),
            (Verb::Reopen, "reabrir"),
            (Verb::Resume, "reanudar"),
            (Verb::RejectCombination, "rechazar la combinación"),
            (
                Verb::RejectOutput {
                    step: "author".into(),
                },
                "rechazar la salida de `author`",
            ),
            (
                Verb::Decide {
                    question: "Q-1".into(),
                },
                "decidir la pregunta `Q-1`",
            ),
            (
                Verb::DecideAnswer {
                    question: "Q-1".into(),
                },
                "responder la pregunta `Q-1`",
            ),
            (
                Verb::DecideDelegate {
                    question: "Q-1".into(),
                },
                "delegar la pregunta `Q-1`",
            ),
            (
                Verb::DecideResearch {
                    question: "Q-1".into(),
                },
                "investigar la pregunta `Q-1`",
            ),
            (
                Verb::DecideBlock {
                    question: "Q-1".into(),
                },
                "dejar abierta la pregunta `Q-1`",
            ),
            (
                Verb::DecideAssumption {
                    question: "Q-1".into(),
                },
                "elegir un supuesto para `Q-1`",
            ),
            (Verb::CatchUp, "ponerse al día"),
            (Verb::Open, "abrir"),
        ];
        for (verb, expected) in cases {
            assert_eq!(title(&verb, Locale::Es), expected, "{verb:?}");
        }
    }

    #[test]
    fn the_english_texts_say_the_same_thing() {
        let q = Verb::DecideBlock {
            question: "Q-1".into(),
        };
        assert_eq!(title(&q, Locale::En), "leave question `Q-1` open");
        assert_eq!(title(&Verb::Check, Locale::En), "check the baselines");
        assert_eq!(operation_title(&Verb::Run, Locale::En), "running");
        assert_eq!(
            command(&Verb::Pause, "t", Locale::En),
            "orquesta pause t --reason \"<text>\""
        );
    }

    #[test]
    fn spanish_decide_block_and_recreate_service() {
        let q = Verb::DecideBlock {
            question: "Q-1".into(),
        };
        assert_eq!(title(&q, Locale::Es), "dejar abierta la pregunta `Q-1`");
        assert_eq!(
            command(&Verb::RecreateService, "t", Locale::Es),
            "orquesta services recreate <servicio>"
        );
    }

    #[test]
    fn every_verb_has_a_title_in_both_languages() {
        for verb in [
            Verb::Review,
            Verb::Fix,
            Verb::Continue,
            Verb::ApproveCombination,
            Verb::ApproveJob,
            Verb::SavePreparation,
            Verb::Run,
            Verb::Check,
            Verb::Pause,
            Verb::Close,
            Verb::Reopen,
            Verb::Resume,
            Verb::RejectCombination,
            Verb::CatchUp,
            Verb::Open,
            Verb::New,
            Verb::Approve,
            Verb::Reject,
            Verb::Add,
            Verb::Module,
            Verb::Scope,
            Verb::AdoptScope,
            Verb::ScopeAck,
            Verb::AcceptBase,
            Verb::Rounds,
            Verb::Link,
            Verb::Research,
            Verb::PrepareProposal,
            Verb::PrepareTest,
            Verb::RecreateService,
        ] {
            for locale in Locale::ALL {
                assert!(!title(&verb, locale).is_empty(), "{verb:?} {locale:?}");
                assert!(
                    !operation_title(&verb, locale).is_empty(),
                    "{verb:?} {locale:?}"
                );
            }
        }
    }
}
