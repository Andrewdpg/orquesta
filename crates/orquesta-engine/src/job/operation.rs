use serde::{Deserialize, Serialize};

/// What a job operation is, for the lock that excludes it (`in-progress`) and for the messages about a
/// busy job. A closed set: the name is written in the lock file, and each one is worded in both languages
/// here, so a new operation cannot reach the person as a raw key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(rename = "LockOperation"))]
pub enum Operation {
    /// The author step of a new job.
    New,
    Review,
    Fix,
    FollowUp,
    Run,
    Proposer,
    Edit,
    AddStep,
    Approve,
    Archive,
    Verify,
    Link,
    Reopen,
    Recover,
    MaxCost,
    Module,
    Scope,
    Accept,
    Agent,
    Rounds,
    Propose,
    CatchUp,
    Research,
}

impl Operation {
    pub fn en(self) -> &'static str {
        match self {
            Self::New => "author",
            Self::Review => "review",
            Self::Fix => "correction",
            Self::FollowUp => "follow-up",
            Self::Run => "run",
            Self::Proposer => "proposer",
            Self::Edit => "edit",
            Self::AddStep => "step addition",
            Self::Approve => "approval",
            Self::Archive => "archiving",
            Self::Verify => "verification",
            Self::Link => "link",
            Self::Reopen => "reopening",
            Self::Recover => "recovery",
            Self::MaxCost => "cost cap",
            Self::Module => "module",
            Self::Scope => "scope",
            Self::Accept => "acceptance",
            Self::Agent => "agent change",
            Self::Rounds => "rounds",
            Self::Propose => "proposal",
            Self::CatchUp => "catch-up",
            Self::Research => "research",
        }
    }

    pub fn es(self) -> &'static str {
        match self {
            Self::New => "autor",
            Self::Review => "revisión",
            Self::Fix => "corrección",
            Self::FollowUp => "seguimiento",
            Self::Run => "corrida",
            Self::Proposer => "propuesta",
            Self::Edit => "edición",
            Self::AddStep => "adición de paso",
            Self::Approve => "aprobación",
            Self::Archive => "archivado",
            Self::Verify => "comprobación",
            Self::Link => "vínculo",
            Self::Reopen => "reapertura",
            Self::Recover => "recuperación",
            Self::MaxCost => "tope de costo",
            Self::Module => "módulo",
            Self::Scope => "alcance",
            Self::Accept => "aceptación",
            Self::Agent => "cambio de agente",
            Self::Rounds => "rondas",
            Self::Propose => "propuesta",
            Self::CatchUp => "puesta al día",
            Self::Research => "investigación",
        }
    }
}
