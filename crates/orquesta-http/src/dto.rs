//! The request bodies that HTTP deserializes. Responses live in
//! `orquesta-presentation`, except the provider ones, which come from the environment without going
//! through the engine; the typed verb of the actions lives in `actions::Action`.

use orquesta_domain::harness::Harness;
use orquesta_owner::operation::Control;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use ts_rs::TS;

/// The body of `POST /api/operations/<id>/control`.
#[derive(Debug, Clone, Deserialize, TS)]
pub struct ControlRequest {
    pub action: Control,
    #[serde(default)]
    pub reason: Option<String>,
}

/// The body of `POST /api/projects/<id>/jobs/<trabajo>/models`.
#[derive(Debug, Default, Deserialize, TS)]
pub struct EditModels {
    #[serde(default)]
    pub models: Option<BTreeMap<String, String>>,
}

/// The body of `POST /api/projects/<id>/jobs/<trabajo>/map`: the whole map as the person left it.
#[derive(Debug, Default, Deserialize, TS)]
pub struct EditMap {
    #[serde(default)]
    pub map: Option<orquesta_domain::research::Map>,
    /// The person confirms the models of an approved map that the policy marks.
    #[serde(default)]
    pub confirm_models: bool,
    /// The `map_digest` of the job's detail the person was looking at: an edit over an older map is refused.
    pub expected: String,
}

/// The body of `POST /api/projects/<id>/jobs/<trabajo>/dependencies`.
#[derive(Debug, Default, Deserialize, TS)]
pub struct EditDependencies {
    #[serde(default)]
    pub dependencies: Option<BTreeMap<String, Vec<String>>>,
}

/// The body of `POST /api/workspaces`: the folder with `workspace.yaml`.
#[derive(Debug, Default, Deserialize, TS)]
pub struct OpenWorkspaceBody {
    pub path: String,
}

/// The body of `POST /api/workspaces/init`: a folder with git repos and no `workspace.yaml` yet.
#[derive(Debug, Default, Deserialize, TS)]
pub struct InitWorkspaceBody {
    pub path: String,
    #[serde(default)]
    #[ts(optional)]
    pub name: Option<String>,
    /// Writes `workspace.yaml`; without it, the manifest is only proposed.
    #[serde(default)]
    pub create: bool,
}

/// The answer of `POST /api/workspaces/init`.
#[derive(Debug, serde::Serialize, TS)]
pub struct InitializedWorkspace {
    pub name: String,
    /// Each project the manifest declares: its id, its name and its folder.
    pub projects: Vec<(String, String, String)>,
    /// The manifest as the file holds it.
    pub text: String,
    pub written: bool,
    /// The folder already holds a `workspace.yaml`: `projects` and `text` are that file's, and it
    /// can only be opened, never created.
    pub exists: bool,
}

/// The body of `POST /api/workspaces/<wid>/projects`.
#[derive(Debug, Default, Deserialize, TS)]
pub struct CreateProject {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub path: Option<String>,
}

/// The body of `POST /api/projects/<id>/context`: the whole list of read-only paths of the project.
#[derive(Debug, Default, Deserialize, TS)]
pub struct ProjectContextBody {
    #[serde(default)]
    pub paths: Vec<String>,
}

/// The body of `POST /api/projects/<id>/policy`: the whole `models` section of the project's policy.
#[derive(Debug, Default, Deserialize, TS)]
pub struct ModelPolicyBody {
    #[serde(default)]
    pub by_default: Option<String>,
    #[serde(default)]
    pub allowed: Vec<String>,
    #[serde(default)]
    pub require_confirmation: Vec<String>,
    #[serde(default)]
    pub allow_mixing: bool,
    /// Role (`review`, `fix`, `explore`) → model, with the harness if it is not the job's own.
    #[serde(default)]
    pub by_role: std::collections::BTreeMap<String, RoleModelBody>,
}

#[derive(Debug, Deserialize, TS)]
pub struct RoleModelBody {
    #[serde(default)]
    pub harness: Option<orquesta_domain::harness::Harness>,
    pub model: String,
}

/// The body of `POST /api/projects/<id>/templates`: an own template, written only if the loader of its
/// kind and the rules floor accept it.
#[derive(Debug, Deserialize, TS)]
pub struct SaveTemplate {
    pub kind: TemplateKind,
    /// Lowercase letters, numbers and hyphens: it names the file, `.orquesta/<intents|chains>/<name>.yaml`.
    pub name: String,
    /// What the template says, as plain data (the page edits it without knowing the file format):
    /// the engine writes the file from it and checks it with the loader of its kind.
    #[ts(type = "unknown")]
    pub definition: serde_json::Value,
    /// Replace an own template of that name (editing it); without it, an existing one is refused.
    #[serde(default)]
    pub overwrite: bool,
}

/// The body of `POST /api/projects/<id>/ask`: a question about the project and, if the project's policy
/// gives no model to the `explore` role, the model to answer with.
#[derive(Debug, Deserialize, TS)]
pub struct AskQuestion {
    pub question: String,
    #[serde(default)]
    #[ts(optional)]
    pub model: Option<String>,
}

/// The body of `POST /api/projects/<id>/templates/delete`: an own template, by kind and file name.
#[derive(Debug, Deserialize, TS)]
pub struct DeleteTemplate {
    pub kind: TemplateKind,
    pub name: String,
}

/// What a template is: one job that starts from an intent, or the linked jobs of a journey.
#[derive(Debug, Clone, Copy, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
pub enum TemplateKind {
    Intent,
    Journey,
}

/// The body of `POST /api/projects/<id>/chains`: a journey template and what it is for.
#[derive(Debug, Default, Deserialize, TS)]
pub struct CreateChain {
    pub template: String,
    /// What the journey is for: it goes where the template's jobs say `{task}`.
    pub task: String,
    /// The prefix of the jobs' ids; without it, one is made from the task.
    #[serde(default)]
    #[ts(optional)]
    pub name: Option<String>,
    /// A label to group the jobs by; it links nothing.
    #[serde(default)]
    #[ts(optional)]
    pub module: Option<String>,
    /// A job of this project the journey continues: its first job starts from it (not with `worktree`).
    #[serde(default)]
    #[ts(optional)]
    pub after: Option<String>,
    /// Create a git worktree named after the journey and the jobs in it.
    #[serde(default)]
    pub worktree: bool,
    #[serde(default)]
    #[ts(optional)]
    pub harness: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub model: Option<String>,
}

/// The body of `POST /api/projects/<id>/worktrees`.
#[derive(Debug, Default, Deserialize, TS)]
pub struct CreateWorktree {
    #[serde(default)]
    pub branch: Option<String>,
    /// The commit a new branch starts from; without it, the main repo's `HEAD`.
    #[serde(default)]
    #[ts(optional)]
    pub base: Option<String>,
}

/// The body of `POST /api/projects/<id>/links/allow` and `…/links/replace`: a link the project page
/// lists (relative to the project).
#[derive(Debug, Default, Deserialize, TS)]
pub struct LinkAction {
    #[serde(default)]
    pub link: Option<String>,
}

/// The body of `POST /api/projects/<id>/plans`.
#[derive(Debug, Default, Deserialize, TS)]
pub struct CreatePlan {
    #[serde(default)]
    #[ts(optional)]
    pub id: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub combination: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub module: Option<String>,
}

/// The body of `POST /api/projects/<id>/jobs/<trabajo>/plan`.
#[derive(Debug, Default, Deserialize, TS)]
pub struct EditPlan {
    #[serde(default)]
    pub combination: Option<String>,
}

/// The body of `POST /api/projects/<id>/jobs/<trabajo>/module`.
#[derive(Debug, Default, Deserialize, TS)]
pub struct ChangeModule {
    #[serde(default)]
    pub module: Option<String>,
}

/// A harness in Settings → Providers. It never carries a token: only its state.
#[derive(Debug, Clone, Serialize, TS)]
pub struct Provider {
    pub harness: Harness,
    pub connected: bool,
    /// Where the credential comes from (`environment` or `store`), if any.
    #[ts(optional)]
    pub origin: Option<String>,
    /// Whether reading the credential failed (e.g. permissions left too open).
    #[ts(optional)]
    pub error: Option<String>,
    pub shape: LoginMethod,
    /// For the `key` shape: the providers it accepts.
    pub providers: Vec<String>,
    /// The login in progress, if there is one.
    #[ts(optional)]
    pub connection: Option<ConnectionView>,
}

#[derive(Debug, Clone, Copy, Serialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum LoginMethod {
    /// Link + code, in a container.
    Oauth,
    /// One API key per provider.
    ApiKey,
}

/// The state of a login in progress. It does not carry the process output.
#[derive(Debug, Clone, Serialize, TS)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum ConnectionView {
    Starting,
    Waiting { link: String },
    Connected,
    Failure { reason: String },
}

/// The body of `POST /api/providers/<harness>/connect`. `provider` and `key` only for the `key`
/// shape.
#[derive(Debug, Default, Deserialize, TS)]
pub struct ConnectProvider {
    #[serde(default)]
    #[ts(optional)]
    pub provider: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub key: Option<String>,
}

/// The body of `POST /api/providers/<harness>/code`.
#[derive(Debug, Default, Deserialize, TS)]
pub struct LoginCode {
    #[serde(default)]
    pub code: String,
}

/// The response of `POST /api/providers/<harness>/test`.
#[derive(Debug, Clone, Serialize, TS)]
pub struct ProviderTest {
    pub ok: bool,
    #[ts(optional)]
    pub reason: Option<String>,
}
