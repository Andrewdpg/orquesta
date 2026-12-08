//! Use cases for decisions and research of questions.

use orquesta_core::JobId;
use orquesta_domain::decisions::{Effect, Output};
use orquesta_domain::harness::Harness;
use orquesta_domain::run::Run;
use orquesta_env::environment::Environment;

use crate::R;
use crate::job::{self, Halt};

pub struct Decide {
    pub job: JobId,
    pub question: String,
    pub output: Output,
}

impl Decide {
    /// The request rule: an answer or an assumption carries text. The HTTP layer calls it before
    /// launching to answer the rejection in the request; `execute` requires it again.
    pub fn validate(&self) -> R<()> {
        let question = orquesta_domain::decisions::id_number(&self.question)
            .map_or_else(|| self.question.clone(), |n| format!("Q-{n}"));
        crate::decisions::require_text(&self.job, &question, &self.output)
    }

    pub fn execute(self, environment: &Environment) -> R<Effect> {
        self.validate()?;
        crate::decisions::decide(
            environment.owner(),
            &environment.root,
            &self.job,
            &self.question,
            self.output,
        )
    }
}

pub struct ResearchQuestion {
    pub job: JobId,
    pub question: String,
    pub harness: Option<Harness>,
    pub model: Option<String>,
    pub max_cost: Option<f64>,
}

impl ResearchQuestion {
    pub fn execute(self, environment: &Environment) -> Result<Run, Halt> {
        job::set_max_cost(
            environment.owner(),
            &environment.root,
            &self.job,
            self.max_cost,
            &environment.origin,
        )?;
        let t = job::load(&environment.root, &self.job)?;
        let harness = self.harness.unwrap_or(t.harness);
        let model = self.model.as_deref().unwrap_or(&t.model);
        job::research_question(
            &environment.root,
            &self.job,
            &self.question,
            harness,
            model,
            environment,
        )
    }
}
