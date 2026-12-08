//! The open question commands: decide, research and list what is waiting for an answer.

use super::job::CostCap;
use clap::Args;

#[derive(Args)]
pub struct Decide {
    #[arg(allow_hyphen_values = true, help = "Job identifier")]
    pub job: String,
    #[arg(allow_hyphen_values = true, help = "Open question (Q-n)")]
    pub question: String,
    #[arg(
        long,
        allow_hyphen_values = true,
        overrides_with = "answer",
        help = "Answer with a text"
    )]
    pub answer: Option<String>,
    #[arg(
        long,
        allow_hyphen_values = true,
        overrides_with = "assumption",
        help = "Leave an assumption with a text"
    )]
    pub assumption: Option<String>,
    #[arg(long, overrides_with = "delegate", help = "Delegate the decision")]
    pub delegate: bool,
    #[arg(
        long,
        overrides_with = "research",
        help = "Research the question with an agent"
    )]
    pub research: bool,
    #[arg(
        long,
        overrides_with = "out_of_scope",
        help = "The question is out of scope: it closes without an answer"
    )]
    pub out_of_scope: bool,
    #[arg(long, overrides_with = "block", help = "Block until it is answered")]
    pub block: bool,
    #[arg(
        long,
        allow_hyphen_values = true,
        overrides_with = "level",
        help = "Level of the block: short, partial or free"
    )]
    pub level: Option<String>,
}

#[derive(Args)]
pub struct ResearchQuestion {
    #[arg(allow_hyphen_values = true, help = "Job identifier")]
    pub job: String,
    #[arg(allow_hyphen_values = true, help = "Open question (Q-n)")]
    pub question: String,
    #[arg(
        long,
        allow_hyphen_values = true,
        overrides_with = "harness",
        help = "Harness that runs the step: claude, opencode or agy"
    )]
    pub harness: Option<String>,
    #[arg(
        long,
        allow_hyphen_values = true,
        overrides_with = "model",
        help = "The agent's model; without it, the one in the global config"
    )]
    pub model: Option<String>,
    #[command(flatten)]
    pub cost: CostCap,
}

#[derive(Args)]
pub struct Decisions {
    #[arg(allow_hyphen_values = true, help = "Job identifier")]
    pub job: String,
}

#[derive(Args)]
pub struct Pending {
    #[arg(
        long,
        overrides_with = "json",
        help = "JSON output for another program"
    )]
    pub json: bool,
}
