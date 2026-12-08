// Type contract generated automatically from Rust.
// DO NOT EDIT BY HAND. To regenerate: UPDATE_TS_CONTRACT=1 cargo test -p orquesta-http --test ts_contract

export type JsonValue = string | number | boolean | null | Array<JsonValue> | { [key: string]: JsonValue };

export type Workspace = { 
/**
 * The workspace id in the catalog: its view and its new projects are requested with it.
 */
id: string, operations: Array<Operation>, name: string, root: string, 
/**
 * What the workspace gives every job of its projects to read (`context` of the manifest, resolved).
 */
context: Array<string>, summary: WorkspaceSummary, projects: Array<Project>, releases: Array<Release>, };

export type OpenedWorkspace = { id: string, root: string, 
/**
 * The manifest name; empty if it cannot be read (`error` says so).
 */
name: string, error?: string, };

export type NewOpenedWorkspace = { id: string, 
/**
 * The projects that could not be registered: the workspace opens anyway and the view marks them.
 */
notices: Array<string>, 
/**
 * The single-use link to enter the workspace. Only for whoever talks through the owner's socket
 * (the person's CLI): over TCP there is already a session.
 */
login?: string, };

export type WorkspaceSummary = { projects: number, jobs: number, pending: number, activity: number, };

export type Project = { 
/**
 * The stable id (`.orquesta/project.yaml`): the API addresses the project with it.
 */
id: string, 
/**
 * The local id from the manifest, for the person.
 */
alias: string, name: string, root: string, error: string | null, jobs: Array<RowView>, pending: Array<PendingView>, activity: Array<ActivityView>, summary: ProjectSummary, modules: Array<string>, notices: Array<Notice>, preparation: Preparation, worktree: Worktree | null, 
/**
 * Folders and files outside the project that every job of it may read (the person's list).
 */
context: Array<string>, 
/**
 * The chain templates of the project (`.orquesta/chains/`), valid or with the reason they are not.
 */
chains: Array<ChainView>, 
/**
 * The model a job of the project starts with: its policy's default, or the built-in one.
 */
default_model: string, };

export type ProjectSummary = { jobs: number, pending: number, activity: number, };

export type Release = { name: string, projects: Array<string>, gates: Array<Gate>, summary: ReleaseSummary, checklist_complete: boolean, };

export type ChainView = { name: string, description: string, 
/**
 * The jobs it creates, in order (their names; the ids add the journey's name).
 */
jobs: Array<ChainJobView>, 
/**
 * Why it cannot be used, if it cannot.
 */
error: string | null, 
/**
 * The YAML of the template, to show it; empty when it could not be read.
 */
source: string, 
/**
 * What the file says as plain data, to edit it without knowing the format, also when it is
 * invalid. `null` if there is no readable file.
 */
definition: unknown, };

export type ChainJobView = { name: string, intent: string, options: Array<string>, 
/**
 * The earlier jobs (by name) it starts from; empty if it starts from none.
 */
after: Array<string>, };

export type ChainDegraded = { job: string, asked: string, used: string, };

export type IntentView = { name: string, label: string, description: string, 
/**
 * Ships with orquesta (and the project has not replaced it).
 */
built_in: boolean, options: Array<IntentOptionView>, 
/**
 * The plan as the template writes it (`{task}` still in the task), with the option each step
 * depends on: «what will happen» is drawn from here.
 */
steps: Array<IntentStepView>, 
/**
 * What the project has to have for the intent to work as itself (`tests`).
 */
requires: string | null, 
/**
 * The intent a job starts with instead when the project lacks what `requires` asks for.
 */
fallback: string | null, 
/**
 * What the page suggests after a job of this intent, first one highlighted.
 */
next: Array<string>, 
/**
 * Set when this project lacks it: the job would start with that intent, and the page says so.
 */
degrades_to: string | null, 
/**
 * Why it cannot be used, if it cannot.
 */
error: string | null, 
/**
 * The YAML of the template, to show it; empty when it could not be read.
 */
source: string, 
/**
 * What the file says as plain data, to edit it without knowing the format; also for an invalid
 * one (that is the one a person opens to fix). `null` if there is no readable file.
 */
definition: unknown, };

export type OriginRef = { project: string, job: string, };

export type IntentOptionView = { name: string, label: string, description: string, };

export type IntentStepView = { name: string, 
/**
 * What the step is, for drawing it: `work`, `instrument`, `review`, `approval`, `divergence`,
 * `map` or `research`.
 */
kind: string, task: string | null, 
/**
 * The step is in the plan only if this option is on.
 */
when: string | null, 
/**
 * The step is in the plan only if this option is off.
 */
unless: string | null, 
/**
 * The role whose model the step takes from the project's policy (`explore`, `review`, `fix`).
 */
role: string | null, 
/**
 * What the policy gives that role, as `harness · model` or just `model`; empty when the policy
 * has nothing for it and the step runs with the job's own agent.
 */
by_policy: string | null, };

export type ReleaseSummary = { projects: number, jobs: number, pending: number, pending_gates: number, };

export type Gate = { id: string, name: string, done: boolean, };

export type Preparation = { dockerfile: boolean, services: boolean, baselines: boolean, last_run: BaselinesLast | null, 
/**
 * Why the preparation state could not be read, if it could not: without this the view would
 * show it empty, as if the project had nothing.
 */
error: string | null, };

export type Worktree = { 
/**
 * The main repo's project id when this installation knows it, otherwise the main repo's path.
 */
of: string, 
/**
 * The checked-out branch; `null` when HEAD is detached.
 */
branch: string | null, };

export type RowView = Row | { project: string, error: string, };

export type PendingView = Pending | { project: string, error: string, };

export type ActivityView = Activity | { project: string, error: string, };

export type Row = { job: string, stage: string, module: string | null, archived: boolean, rejection: Rejection | null, harness: Harness, model: string, task: string, cursor: number, 
/**
 * How many steps the approved plan has; 0 without one. With `cursor` it says «step 2 of 4».
 */
steps_total: number, approval: Approval | null, runs: number, cost_usd: number, 
/**
 * The job's cost cap, which counts everything it has spent (not per launch); `None` if it has none.
 */
max_cost_usd?: number, runs_without_cost_data: number, seconds: number, rejections: number, last_run: string | null, in_progress: InProgress | null, lock: Lock | null, interrupted: string | null, 
/**
 * The origins approved again since the job took them: its base is out of date.
 */
out_of_date: Array<string>, 
/**
 * Unix seconds of the job's last change (newest file in its folder); 0 if unknown.
 */
changed_unix: number, 
/**
 * The jobs this one continues (its origins), by project and id: with them the page draws the
 * neighbors of a job, and the jobs that continue it are the ones that list it here. Written only
 * when there are any, so the JSON of a job with none is what it always was.
 */
part_of: Array<OriginRef> | undefined, 
/**
 * The intent template the job started from; absent for a job made by hand.
 */
intent?: string, 
/**
 * The workspace adds it; it does not appear in `status --json`.
 */
project: string | null, };

export type JobDetail = { row: Row, baselines: BaselinesLast | null, 
/**
 * Red checks the person accepted for this job: not judged.
 */
accepted_bases: Array<Accepted>, 
/**
 * Findings left open when the job was approved.
 */
observations: Array<Observation>, combination: CombinationWithRequests | null, combination_file: string | null, combination_error: string | null, policy: ModelPolicy, audit: ModelAudit | null, graph: Graph | null, dag_state: DagStateView | null, proposer: Proposer, add_actions: Array<AddAction>, map: Map | null, map_path: string | null, map_error: string | null, 
/**
 * Whether the map can be changed now: before its approval, after it with nothing running, or not.
 */
map_edit: MapEditing, 
/**
 * Before approving: the areas whose agent the policy asks the person to confirm.
 */
map_confirm: Array<string>, 
/**
 * A fingerprint of the map that can be edited now; the edit sends it back (`expected`).
 */
map_digest: string | null, runs: Array<RunDetail>, runs_total: number, sessions_total: number, artifacts: Array<Artifact>, area: string | null, artifacts_area: Array<Artifact>, 
/**
 * The file with the answer of a job that answers a question, once its step wrote it.
 */
answer_path: string | null, 
/**
 * How many agents a fan-out (the research of the areas) runs at once: `--parallel`, `ORQUESTA_PARALLEL`,
 * the global config or the default. `None` if it cannot be read.
 */
parallel: number | null, 
/**
 * What each researched area found, read on every request like `artifacts_area`.
 */
findings: Array<AreaFindings>, pending: Array<Pending>, decisions: Array<DecisionWithFrom>, in_discovery: Array<string>, changes: Array<RepoChange>, foreign: Array<Foreign>, 
/**
 * The jobs it starts from (`part_of`) and what its steps receive of each.
 */
origins: Array<OriginView>, marks: { [key in string]: Array<[string, number]> } | null, marks_error: string | null, decisions_error: string | null, activity: Activity | null, growths: Array<GrowthRecord>, pending_growth: Array<PendingGrowth>, 
/**
 * What the job covers: paths in, out, and read-only context.
 */
scope: Scope, 
/**
 * The done agent steps older than the current scope; empty when none, or when they cannot be read.
 */
scope_affected: Array<string>, 
/**
 * The project's declared checks, in order, each with its state after the last run; empty if it declares none.
 */
checks: Array<CheckRow>, 
/**
 * What was approved or rejected for this job, oldest first.
 */
approvals: Array<ApprovalEntry>, };

export type RunRole = "author" | "follow_up" | "review" | "fix" | "research" | "divergence" | "map" | "structure" | "writing" | "judge" | "instrument" | "proposer" | "other";

export type RunDetail = { name: string, 
/**
 * What the run is, as data: the UI does not read it from the name.
 */
role: RunRole, 
/**
 * A retry to fix the shape of what the agent left.
 */
shape: boolean, 
/**
 * The area of a research or the approach of a divergence.
 */
subject: string | null, 
/**
 * The declared plan step the run belongs to.
 */
step: string | null, state: string, interrupted_reason: string | null, closed: boolean, events: number, tools: number, errors: number, last: string, cost_usd: number, session: string | null, seconds: number, rejections: number, final_text: string, prompt: string | null, files: Array<string>, commands: Array<string>, when: number | null, log: string, };

export type ApprovalEntry = { 
/**
 * `combination` for the plan, or the name of what was approved (`output-<step>`).
 */
what: string, 
/**
 * `as_is`, `edited` or `rejected`.
 */
outcome: string, by: string, reason: string | null, unix: number, };

export type CheckRow = { name: string, state: CheckState, };

export type CheckState = "pass" | "red" | "not_run";

export type Proposer = { task: string, file: string, current: string, previous: string | null, harness: string | null, model: string | null, source: string, runs: Array<RunProposer>, };

export type RunProposer = { name: string, session: string | null, when: number | null, cost_usd: number, seconds: number, closed: boolean, state: string, interrupted_reason: string | null, prompt: string | null, };

export type DagStateView = { pending_baselines?: Array<string>, nodes: { [key in string]: DagNode }, retained?: Array<string>, };

export type DagNode = { run?: string | null, state: NodeState, reason?: string | null, session?: string | null, };

export type NodeState = "pending" | "running" | "done" | "failed";

export type Graph = { mode: string, dependencies: { [key in string]: Array<string> }, waves: Array<Array<string>>, max_width: number, errors: Array<string>, };

export type CombinationWithRequests = { steps: Array<StepWithRequest>, };

export type StepWithRequest = { requested_by?: string, name: string, role?: string | null, 
/**
 * Harness, model, session and task go on every step that runs an agent, and on no approval step.
 */
harness?: Harness | null, model?: string | null, session?: Session | null, task?: string | null, 
/**
 * Explicit dependencies of the plan. `None` on all steps keeps the linear chain it always had; if
 * any step declares it, all of them do, and a root uses `[]`.
 */
depends_on?: Array<string> | null, 
/**
 * Without `writes`, the step writes to the whole project.
 */
writes?: Array<string> | null, 
/**
 * Files the step leaves inside its `writes`: orquesta copies them to `.orquesta/` when it finishes,
 * which is what an approval step shows and freezes.
 */
produces?: Array<string>, 
/**
 * Files or directories from outside the project, read-only, for the step's agent.
 */
context?: Array<string>, 
/**
 * A specific request for a review, in addition to the evidence rules.
 */
focus?: string | null, 
/**
 * The decision that a fix applies with `shape: answer`; it is used to ask for the marks of that
 * assumption and not the generic list.
 */
decision?: string | null, 
/**
 * Person approval step: the name of an earlier step whose output is approved. It runs no agent;
 * `run` halts there until the person approves.
 */
approves?: string | null, freezes?: Array<string>, before?: Array<Check>, after?: Array<Check>, shape?: DeclaredShape, instrument?: boolean, measures?: string | null, 
/**
 * The step measures an experiment: it carries `measures`, like everything that measures (rule 3 of the floor).
 */
experiment?: boolean, mutation?: string | null, 
/**
 * Approaches of `divergence::APPROACHES`: an independent run for each one, and a judge.
 */
divergence?: Array<string> | null, 
/**
 * Approaches of `divergence::MAP_APPROACHES`: an independent run for each one that proposes
 * what to research, with no judge.
 */
map_divergence?: Array<string> | null, 
/**
 * The step proposes the structure of the deliverable in `<its writes>/structure.yaml`, which becomes
 * what it produces so that a person approves it.
 */
proposes_structure?: boolean, 
/**
 * The step that proposed the structure this step fulfills; it goes with `deliverable`.
 */
structure?: string | null, 
/**
 * Where this step writes the deliverable that orquesta checks against the approved structure.
 */
deliverable?: string | null, 
/**
 * The step joins the proposals of the previous `map_divergence` in `<its writes>/map.yaml`, which
 * becomes what it produces so that a person approves it.
 */
proposes_map?: boolean, 
/**
 * The step with `proposes_map` whose approved map is researched: one agent per area, each in
 * `<its writes>/<area>/`.
 */
researches?: string | null, };

export type CombinationStep = { name: string, role?: string | null, 
/**
 * Harness, model, session and task go on every step that runs an agent, and on no approval step.
 */
harness?: Harness | null, model?: string | null, session?: Session | null, task?: string | null, 
/**
 * Explicit dependencies of the plan. `None` on all steps keeps the linear chain it always had; if
 * any step declares it, all of them do, and a root uses `[]`.
 */
depends_on?: Array<string> | null, 
/**
 * Without `writes`, the step writes to the whole project.
 */
writes?: Array<string> | null, 
/**
 * Files the step leaves inside its `writes`: orquesta copies them to `.orquesta/` when it finishes,
 * which is what an approval step shows and freezes.
 */
produces?: Array<string>, 
/**
 * Files or directories from outside the project, read-only, for the step's agent.
 */
context?: Array<string>, 
/**
 * A specific request for a review, in addition to the evidence rules.
 */
focus?: string | null, 
/**
 * The decision that a fix applies with `shape: answer`; it is used to ask for the marks of that
 * assumption and not the generic list.
 */
decision?: string | null, 
/**
 * Person approval step: the name of an earlier step whose output is approved. It runs no agent;
 * `run` halts there until the person approves.
 */
approves?: string | null, freezes?: Array<string>, before?: Array<Check>, after?: Array<Check>, shape?: DeclaredShape, instrument?: boolean, measures?: string | null, 
/**
 * The step measures an experiment: it carries `measures`, like everything that measures (rule 3 of the floor).
 */
experiment?: boolean, mutation?: string | null, 
/**
 * Approaches of `divergence::APPROACHES`: an independent run for each one, and a judge.
 */
divergence?: Array<string> | null, 
/**
 * Approaches of `divergence::MAP_APPROACHES`: an independent run for each one that proposes
 * what to research, with no judge.
 */
map_divergence?: Array<string> | null, 
/**
 * The step proposes the structure of the deliverable in `<its writes>/structure.yaml`, which becomes
 * what it produces so that a person approves it.
 */
proposes_structure?: boolean, 
/**
 * The step that proposed the structure this step fulfills; it goes with `deliverable`.
 */
structure?: string | null, 
/**
 * Where this step writes the deliverable that orquesta checks against the approved structure.
 */
deliverable?: string | null, 
/**
 * The step joins the proposals of the previous `map_divergence` in `<its writes>/map.yaml`, which
 * becomes what it produces so that a person approves it.
 */
proposes_map?: boolean, 
/**
 * The step with `proposes_map` whose approved map is researched: one agent per area, each in
 * `<its writes>/<area>/`.
 */
researches?: string | null, };

export type Harness = "claude" | "opencode" | "agy";

export type Session = "new" | "author";

export type DeclaredShape = "free" | "review" | "answer";

export type Check = { name: string, command: string, wait: CheckExpectation, };

export type CheckExpectation = "pass" | "failure" | { "code": number };

export type Stage = "approved" | "closed" | "proposal" | "ready" | "halted" | "paused" | "run" | "wait";

export type Rejection = { reason: string, unix: number, 
/**
 * Stage in which it was rejected: `proposal` or `wait`.
 */
stage: Stage, step?: string | null, };

export type Approval = { by: string, unix: number, 
/**
 * The reason for the red baselines that the person accepted with `--seen`; without red, it is absent.
 */
failing_baselines?: { en: string, es: string }, 
/**
 * The open questions or unconfirmed assumptions that the person accepted with `--seen`.
 */
unconfirmed?: Array<string>, };

export type Lock = { pid: number, origin: string, step: LockOperation, from: number, };

export type InProgress = { step: string, 
/**
 * How many items the step declares: approaches, or areas to research from the approved map.
 */
total: number, 
/**
 * How many of those items already have their `hecho-` mark.
 */
ready_nodes: number, 
/**
 * Seconds since the last write to any of its logs; `None` if none has started yet
 * (not the same as "active 0s ago").
 */
no_activity: number | null, 
/**
 * One element for each one that has a log; declared ones that have not started yet do not appear.
 */
elements: Array<InProgressElement>, };

export type LockOperation = "new" | "review" | "fix" | "follow-up" | "run" | "proposer" | "edit" | "add-step" | "approve" | "archive" | "verify" | "link" | "reopen" | "recover" | "max-cost" | "module" | "scope" | "accept" | "agent" | "rounds" | "propose" | "catch-up" | "research";

export type InProgressElement = { name: string, events: number, tools: number, errors: number, last: string, seconds: number, ready: boolean, 
/**
 * Files the agent wrote or edited, relative to the root when possible.
 */
files: Array<string>, 
/**
 * Shell commands, each on one line.
 */
commands: Array<string>, };

export type BaselinesLast = { unix: number, 
/**
 * The checks that already failed when the job started, before it changed anything: the
 * project's problem, not the job's. They are not run again to judge the job and no agent is
 * sent to fix them. `None` while the start has not been measured.
 */
already_red?: Array<CheckDetail>, } & ({ "state": "pass" } | { "state": "not_met", reason: { en: string, es: string }, check?: CheckDetail | null, } | { "state": "could_not", reason: { en: string, es: string }, check?: CheckDetail | null, });

export type Decision = { id: string, question: string, level: QuestionLevel, options: Array<string>, depends: string, is_discovered?: string | null, answers?: string | null, step: string, mark: DecisionMark, decision?: string | null, why?: string | null, by?: string | null, unix: number, 
/**
 * When the decision changed and applying it in the code was left pending. It is cleared when a
 * fix for that decision finishes.
 */
fix_pending_unix?: number | null, 
/**
 * When it was resolved and it was left pending that the author carry on with the decision. It is
 * cleared when a `follow_up` finishes well.
 */
continue_pending_unix?: number | null, history: Array<DecisionChange>, };

export type DecisionWithFrom = { de?: string, id: string, question: string, level: QuestionLevel, options: Array<string>, depends: string, is_discovered?: string | null, answers?: string | null, step: string, mark: DecisionMark, decision?: string | null, why?: string | null, by?: string | null, unix: number, 
/**
 * When the decision changed and applying it in the code was left pending. It is cleared when a
 * fix for that decision finishes.
 */
fix_pending_unix?: number | null, 
/**
 * When it was resolved and it was left pending that the author carry on with the decision. It is
 * cleared when a `follow_up` finishes well.
 */
continue_pending_unix?: number | null, history: Array<DecisionChange>, };

export type DecisionChange = { mark: DecisionMark, decision?: string | null, by?: string | null, unix: number, 
/**
 * The level the question took in this change, if it changed.
 */
level?: QuestionLevel | null, };

export type QuestionLevel = "short" | "partial" | "free";

export type DecisionMark = "open" | "answered" | "assumption" | "delegated" | "researched" | "out_of_scope";

export type ModelPolicy = { file: string | null, error: string | null, source: string, allowed: Array<string>, allow_mixing: boolean, by_default: string | null, require_confirmation: Array<string>, 
/**
 * The model each role takes, as `harness · model` or just `model`.
 */
by_role: { [key in string]: string }, };

export type ModelAudit = { notices: Array<ModelNotice>, distinct: number, outside_policy: boolean, mixes: boolean, steps: { [key in string]: StepAudit }, by_model: { [key in string]: number }, requires_confirmation: boolean, };

export type StepAudit = { expensive: boolean, outside_policy: boolean, model: string, reasons: Array<StepReason>, requires_confirmation: boolean, };

export type StepReason = "not_allowed" | "expensive" | "in_confirmation";

export type ModelNotice = { "kind": "outside_policy", models: Array<string>, } | { "kind": "requires_confirmation", models: Array<string>, } | { "kind": "mixes", count: number, parts: Array<string>, };

export type AddAction = "review" | "fix" | "followup" | "edit" | "agent";

export type Map = { areas: Array<MapArea>, };

export type MapArea = { name: string, decision: MapDecision, why: string, questions: Array<string>, 
/**
 * The proposals the area came from, by name. The agent that merges the proposals fills it in.
 */
from?: Array<string>, 
/**
 * Who researches this area, if not whoever the step says. A person sets it before approving the map.
 */
agent?: AreaAgent | null, };

export type AreaAgent = { harness?: Harness | null, model: string, };

export type MapDecision = "research" | "not_applicable" | "verified";

export type RepoChange = { repo: string, files: Array<FileChange>, messages: Array<MessageChange>, };

export type FileChange = { file: string, steps: Array<string>, deleted: boolean, pending: boolean, 
/**
 * Lines the job added to the file and took from it, over the whole job. `None` for a binary file or
 * when no diff was kept (a job from before the record, or one whose record could not be read).
 */
added?: number | null, removed?: number | null, 
/**
 * The file did not exist before the job (same source as the counts: the job's record).
 */
new: boolean, };

export type MessageChange = { step: string, text: string, by_agent: boolean, };

export type Foreign = { file: string, task: string, approved: boolean, };

export type GrowthRecord = { asked: string, why: string, steps: Array<string>, outcome: HistoryOutcome, reason?: string, unix: number, };

export type HistoryOutcome = "pending" | "applied" | "discarded";

export type PendingGrowth = { asked: string, why: string, steps: Array<string>, };

export type OriginView = { job: string, 
/**
 * The stable id of the origin's project: the UI sends it back to keep the base.
 */
project: string, root: string, 
/**
 * The origin's approval time the job took.
 */
seen: number | null, 
/**
 * Approved again, with a different deliverable, since the job took it.
 */
changed: boolean, 
/**
 * False if the origin can no longer be read: the steps carry on without it.
 */
accessible: boolean, 
/**
 * The origin is halted: the job cannot be approved until it is resolved (the engine refuses it).
 */
halted: boolean, 
/**
 * What the steps receive mounted read-only (absolute paths).
 */
files: Array<string>, deleted_files: Array<string>, 
/**
 * The steps whose handoff notes go into the prompt.
 */
notes: Array<string>, };

export type Pending = { job: string, module: string | null, stage: string, action: string, title: string, detail: unknown, reason: string, evidence: Array<string>, consequence: string, command: string, alternatives: Array<Alternative>, 
/**
 * The workspace adds it; it does not appear in `pending --json`.
 */
project: string | null, };

export type Alternative = { action: string, title: string, detail: unknown, consequence: string, seen: boolean, command: string, };

export type Activity = { job: string, stage: string, cursor: number, total_steps: number | null, step: string, no_activity: number | null, total_agents: number | null, agents: Array<Agent>, growths: Array<string>, 
/**
 * The workspace adds it; it does not appear in `activity --json`.
 */
project: string | null, };

export type Agent = { name: string, ready: boolean, last: string, no_activity: number, files: Array<string>, commands: Array<string>, };

export type Action = { "action": "new" } & NewJobRequest | { "action": "approve" } & ApproveRequest | { "action": "reject" } & RejectRequest | { "action": "run" } & RunRequest | { "action": "resume" } & RunRequest | { "action": "review" } & ReviewRequest | { "action": "fix" } & FixRequest | { "action": "continue" } & FollowUpRequest | { "action": "catch-up" } & CatchUpRequest | { "action": "add-step" } & AddStepRequest | { "action": "module" } & ModuleRequest | { "action": "scope" } & ScopeRequest | { "action": "adopt-scope" } & AdoptScopeRequest | { "action": "scope-ack" } & ScopeAckRequest | { "action": "accept-base" } & AcceptBaseRequest | { "action": "rounds" } & RoundsRequest | { "action": "link" } & LinkRequest | { "action": "check" } & CheckRequest | { "action": "decide" } & DecideRequest | { "action": "research" } & ResearchRequest | { "action": "pause" } & PauseRequest | { "action": "close" } & CloseRequest | { "action": "reopen" } & ReopenRequest | { "action": "prepare-propose" } & PreparePropose | { "action": "prepare-test" } & PrepareTest | { "action": "recreate-service" } & RecreateService;

export type OriginRequest = { 
/**
 * The stable id of the project (`.orquesta/project.yaml`), not the alias from the manifest.
 */
project: string, job: string, };

export type NewJobRequest = { project: string, id?: string, task?: string, module?: string, plan: boolean, harness?: string, model?: string, part_of: Array<OriginRequest>, writes: Array<string>, context: Array<string>, scope_inside: Array<string>, scope_outside: Array<string>, scope_context: Array<string>, max_cost?: number, 
/**
 * The job pauses, with the reason, if the project has no baselines to verify it with.
 */
require_verification: boolean, intent?: string, options: Array<string>, };

export type ApproveRequest = { project: string, job?: string, seen: boolean, confirm_models: boolean, };

export type RejectRequest = { project: string, job?: string, reason?: string, };

export type RunRequest = { project: string, job?: string, parallel?: number, seen: boolean, reason?: string, max_cost?: number, };

export type ReviewRequest = { project: string, job?: string, harness?: string, model?: string, focus?: string, seen: boolean, max_cost?: number, };

export type FixRequest = { project: string, job?: string, harness?: string, model?: string, message?: string, decision?: string, seen: boolean, max_cost?: number, };

export type FollowUpRequest = { project: string, job?: string, harness?: string, model?: string, message?: string, seen: boolean, max_cost?: number, };

export type CatchUpRequest = { project: string, job?: string, harness?: string, model?: string, seen: boolean, max_cost?: number, };

export type AddStepRequest = { project: string, job?: string, task?: string, harness?: string, model?: string, seen: boolean, max_cost?: number, };

export type ModuleRequest = { project: string, job?: string, module?: string, };

export type ScopeRequest = { project: string, job?: string, inside: Array<string>, outside: Array<string>, context: Array<string>, };

export type AdoptScopeRequest = { project: string, job?: string, inside: Array<string>, outside: Array<string>, context: Array<string>, 
/**
 * `Q-n` ids of the job's questions to close as out of scope.
 */
questions: Array<string>, };

export type ScopeAckRequest = { project: string, job?: string, 
/**
 * Names of the steps whose report is kept as it is; the ones not affected are ignored.
 */
steps: Array<string>, };

export type AcceptBaseRequest = { project: string, job?: string, 
/**
 * The check's name in `baselines.yaml`; the engine refuses one the project does not declare.
 */
check: string, note: string, 
/**
 * Takes the acceptance back: the check is judged again.
 */
revoke: boolean, };

export type RoundsRequest = { project: string, job?: string, 
/**
 * How many more reviews; it must be at least 1.
 */
extra: number, note: string, };

export type RoundRelease = { by: string, unix: number, extra: number, note?: string, };

export type Observation = { number: number, title: string, files?: Array<string>, };

export type Scope = { 
/**
 * Project-relative prefixes the job works on. Empty: everything not excluded.
 */
inside?: Array<string>, 
/**
 * Project-relative prefixes the job must not touch.
 */
outside?: Array<string>, 
/**
 * Project-relative prefixes to read for context, never to write.
 */
context?: Array<string>, 
/**
 * Grows with every change: a run records the one it ran under, so a later change shows which
 * finished steps are now affected.
 */
revision: number, };

export type LinkRequest = { project: string, job?: string, part_of: Array<OriginRequest>, 
/**
 * "Keep as is": the origins already linked take their current approval as seen, without running
 * anything, so the job stops showing its base as out of date.
 */
keep_base: boolean, };

export type CheckRequest = { project: string, job?: string, seen: boolean, };

export type DecideRequest = { project: string, job?: string, question?: string, output?: string, text?: string, level?: string, };

export type ResearchRequest = { project: string, job?: string, question?: string, harness?: string, model?: string, max_cost?: number, };

export type PauseRequest = { project: string, job?: string, reason?: string, seen: boolean, };

export type CloseRequest = { project: string, job?: string, seen: boolean, };

export type ReopenRequest = { project: string, job?: string, reason?: string, };

export type PreparePropose = { project: string, job?: string, harness?: string, model?: string, };

export type PrepareTest = { project: string, job?: string, };

export type RecreateService = { project: string, job?: string, service?: string, };

export type Control = "pause" | "stop" | "resume";

export type ControlRequest = { action: Control, reason: string | null, };

export type Operation = { action: string, stop_requested: boolean, state: string, end: number | null, id: string, start: number, message: string, reason: string | null, pause_requested: boolean, progress: string | null, 
/**
 * What changes when the agent does something (a new tool, another file), and not with the clock:
 * whoever prints progress as lines prints one only when this changes.
 */
progress_key: string | null, project: string, project_name: string, can_stop: boolean, can_pause: boolean, can_resume: boolean, title: string, job: string | null, 
/**
 * The class of the halt that ended it (`gate`, `question`, `error`…): the CLI exit code
 * comes from it.
 */
halt: string | null, 
/**
 * The class of the error that ended it (`Kind::name`): the CLI exits with its code when the
 * halt is a failure and not a stop.
 */
kind: string | null, 
/**
 * What the case left besides the message: the run (steps, cost, baselines, notes), the
 * baselines of a check, and the effect of a decision. With this the CLI reports just as it
 * does in its own process.
 */
run: Run | null, baselines: Outcome | null, effect: Effect | null, path: string | null, };

export type Run = { session: string | null, 
/**
 * This run alone. With Claude, `runs` computes it by subtracting the session's previous accumulated
 * total; read on its own, a Claude run does not know how much of it is its share.
 */
cost_usd: number, 
/**
 * The session's accumulated total that Claude reports in its last `result`.
 */
session_cost: number | null, seconds: number, rejections: Array<string>, final_text: string, 
/**
 * Claude reports the accumulated cost of the whole session, teammates included, and also the cost of
 * earlier runs that resumed it. OpenCode reports only the cost of this run.
 */
accumulated_cost: boolean, 
/**
 * What orquesta has to say besides the result: what was kept from an earlier attempt.
 */
notes: Array<{ en: string, es: string }>, 
/**
 * The log managed to close its result. A run without a close is one that may have been cut off.
 */
closed: boolean, 
/**
 * The final baselines outcome of this command, if the project declares them.
 */
baselines: Outcome | null, 
/**
 * The steps that ran in this command, in the order they finished. Empty when the run did not go
 * through the scheduler.
 */
steps: Array<StepRun>, };

export type StepRun = { name: string, run: Run, };

export type Outcome = { "state": "pass" } | { "state": "not_met", reason: { en: string, es: string }, check?: CheckDetail | null, } | { "state": "could_not", reason: { en: string, es: string }, check?: CheckDetail | null, };

export type CheckDetail = { name: string, exit: CheckExit, 
/**
 * The last lines of the command's output.
 */
tail: string, };

export type Accepted = { check: string, by: string, unix: number, note?: string, };

export type CheckExit = { "code": number } | "signal";

export type Notice = "no_checks" | "no_dockerfile";

export type Effect = "nothing" | "continue" | "fix" | "research" | "delegate";

export type EditModels = { models: { [key in string]: string } | null, };

export type EditDependencies = { dependencies: { [key in string]: Array<string> } | null, };

export type EditMap = { map: Map | null, 
/**
 * The person confirms the models of an approved map that the policy marks.
 */
confirm_models: boolean, 
/**
 * The `map_digest` of the job's detail the person was looking at: an edit over an older map is refused.
 */
expected: string, };

export type MapEdited = { saved: boolean, confirm: Array<string>, };

export type MapEditing = "no" | "before_approval" | "after_approval" | "running";

export type OpenWorkspaceBody = { path: string, };

export type InitWorkspaceBody = { path: string, name?: string, 
/**
 * Writes `workspace.yaml`; without it, the manifest is only proposed.
 */
create: boolean, };

export type InitializedWorkspace = { name: string, 
/**
 * Each project the manifest declares: its id, its name and its folder.
 */
projects: Array<[string, string, string]>, 
/**
 * The manifest as the file holds it.
 */
text: string, written: boolean, 
/**
 * The folder already holds a `workspace.yaml`: `projects` and `text` are that file's, and it
 * can only be opened, never created.
 */
exists: boolean, };

export type CreateProject = { name: string | null, path: string | null, };

export type CreateWorktree = { branch: string | null, 
/**
 * The commit a new branch starts from; without it, the main repo's `HEAD`.
 */
base?: string, };

export type ProjectContextBody = { paths: Array<string>, };

export type ModelPolicyBody = { by_default: string | null, allowed: Array<string>, require_confirmation: Array<string>, allow_mixing: boolean, 
/**
 * Role (`review`, `fix`, `explore`) → model, with the harness if it is not the job's own.
 */
by_role: { [key in string]: RoleModelBody }, };

export type RoleModelBody = { harness: Harness | null, model: string, };

export type CreateChain = { template: string, 
/**
 * What the journey is for: it goes where the template's jobs say `{task}`.
 */
task: string, 
/**
 * The prefix of the jobs' ids; without it, one is made from the task.
 */
name?: string, 
/**
 * A label to group the jobs by; it links nothing.
 */
module?: string, 
/**
 * A job of this project the journey continues: its first job starts from it (not with `worktree`).
 */
after?: string, 
/**
 * Create a git worktree named after the journey and the jobs in it.
 */
worktree: boolean, harness?: string, model?: string, };

export type ChainCreated = { ok: boolean, 
/**
 * The stable id of the project that holds them (a new worktree's, if one was made).
 */
project: string, root: string, jobs: Array<string>, 
/**
 * The jobs whose intent needed tests this project cannot verify, and so started as another.
 */
degraded: Array<ChainDegraded>, };

export type SaveTemplate = { kind: TemplateKind, 
/**
 * Lowercase letters, numbers and hyphens: it names the file, `.orquesta/<intents|chains>/<name>.yaml`.
 */
name: string, 
/**
 * What the template says, as plain data (the page edits it without knowing the file format):
 * the engine writes the file from it and checks it with the loader of its kind.
 */
definition: unknown, 
/**
 * Replace an own template of that name (editing it); without it, an existing one is refused.
 */
overwrite: boolean, };

export type AskQuestion = { question: string, model?: string, };

export type Asked = { text: string, cost_usd: number, seconds: number, 
/**
 * `harness · model`, or just the model for Claude.
 */
agent: string, 
/**
 * The files the agent opened to answer.
 */
read: Array<string>, };

export type DeleteTemplate = { kind: TemplateKind, name: string, };

export type TemplateKind = "intent" | "journey";

export type TemplateSaved = { name: string, 
/**
 * Where it lives, relative to the project.
 */
path: string, };

export type ProjectContextSaved = { ok: boolean, paths: Array<string>, };

export type CreatePlan = { id?: string, combination?: string, module?: string, };

export type Provider = { harness: Harness, connected: boolean, 
/**
 * Where the credential comes from (`environment` or `store`), if any.
 */
origin?: string, 
/**
 * Whether reading the credential failed (e.g. permissions left too open).
 */
error?: string, shape: LoginMethod, 
/**
 * For the `key` shape: the providers it accepts.
 */
providers: Array<string>, 
/**
 * The login in progress, if there is one.
 */
connection?: ConnectionView, };

export type LoginMethod = "oauth" | "api_key";

export type ConnectionView = { "state": "starting" } | { "state": "waiting", link: string, } | { "state": "connected" } | { "state": "failure", reason: string, };

export type ConnectProvider = { provider?: string, key?: string, };

export type LoginCode = { code: string, };

export type ProviderTest = { ok: boolean, reason?: string, };

export type EditPlan = { combination: string | null, };

export type ChangeModule = { module: string | null, };

export type LinkAction = { link: string | null, };

export type OutsideLink = { 
/**
 * The link, relative to the project.
 */
link: string, 
/**
 * Its canonical target on the host.
 */
target: string, 
/**
 * The person allowed runs that do not write it to read that target.
 */
readable: boolean, };

export type BaselineCheck = { name: string, command: string, 
/**
 * Project-relative files whose content decides whether an `environment` command has to run
 * again (a lockfile, a `pom.xml`): while they and the command are the same, the job skips it.
 */
inputs?: Array<string>, 
/**
 * Project-relative prefixes this check belongs to: with a job scope, it runs only if the scope's
 * `inside` overlaps one of them. Empty means it always runs.
 */
paths?: Array<string>, };

export type Baselines = { environment: Array<BaselineCheck>, checks: Array<BaselineCheck>, guidelines: Array<string>, attempts: number, };

export type ServiceFile = { from: string, to: string, };

export type Service = { name: string, 
/**
 * Empty for a host service (`host_port`): nothing runs.
 */
image: string, 
/**
 * A port of the person's own machine the agent may reach, as `host.docker.internal:<port>`. The
 * entry runs nothing; it only tells the agent where it is, like any other service.
 */
host_port?: number | null, 
/**
 * Runs with `sh -c`, so the operator can write it as in their terminal.
 */
command: string | null, 
/**
 * Only to tell the agent where it is: it is not published on the host.
 */
port: number, 
/**
 * Names of host variables: the value never goes through the YAML or the command line.
 */
environment: Array<string>, files: Array<ServiceFile>, 
/**
 * Command that runs inside the service to return it to its base state.
 */
restore: string | null, };

export type Piece<T> = { value: T | null, text: string | null, error: string | null, comments: boolean, };

export type Proposal = { job: string, dockerfile: string | null, services: Piece<Array<Service>>, baselines: Piece<Baselines>, why: string | null, 
/**
 * What is still missing or does not validate after the retry, so it is not lost in the UI.
 */
errors: Array<string>, running: boolean, };

export type State = { dockerfile: string | null, services: Piece<Array<Service>>, baselines: Piece<Baselines>, proposal: Proposal | null, last_run: BaselinesLast | null, 
/**
 * The pieces on disk with content the person did not accept (`Dockerfile`, `services.yaml`):
 * they came with the repo or were edited by hand. Until they are accepted, the image is not built
 * and no services are brought up.
 */
unaccepted: Array<string>, };

export type Save = { dockerfile?: string, services?: Array<Service>, baselines?: Baselines, proposal?: string, 
/**
 * Confirms that the pieces of the proposal this save leaves out (invalid ones, or ones the person
 * did not keep) are lost when the proposal is archived. Without it, saving refuses to lose them.
 */
discard?: boolean, 
/**
 * Confirms that the services' project-relative `files.from` are copied outside the project (the
 * agent writes inside it) and replaced by the copy. Without it they are refused, as always.
 */
copy_files?: boolean, };

export type Error = { error: string, code?: string, kind?: string, };

export type Ok = { ok: boolean, };

export type ProjectCreated = { ok: boolean, id: string, };

export type WorktreeCreated = { ok: boolean, 
/**
 * The stable id of the worktree's project.
 */
id: string, root: string, 
/**
 * How many open workspaces it was registered in; with none, no workspace shows it.
 */
workspaces: number, };

export type PlanCreated = { ok: boolean, job: string, };

export type OperationCreated = { operation: string, };

export type ControlCreated = { operation: string, state: string, };

export type ProviderModels = { harness: string, models: Array<string>, source: string, error: string | null, };

export type ServerDir = { name: string, path: string, git: boolean, orquesta: boolean, };

export type ServerDirs = { path: string, parent: string | null, dirs: Array<ServerDir>, };

export type ProjectFiles = { files: Array<string>, truncated: boolean, };

export type Artifact = { path: string, bytes: number, kind: string, large: boolean, };

export type ArtifactContent = { path: string, text: string, bytes: number, };

export type AreaFindings = { area: string, findings: Array<FindingView>, };

export type FindingView = { number: number, title: string, kind: string, source: string, quote: string | null, };

export type FileDiff = { repo: string, file: string, step: string | null, available: boolean, diff: string, truncated: boolean, };

export type DockerState = "not_installed" | "not_running" | "image_missing" | "building" | "ready";

export type DockerBuild = { running: boolean, step: number | null, steps: number | null, tail: Array<string>, finished: boolean | null, };

export type DockerStatus = { state: DockerState, build: DockerBuild, };

export type Trace = { name: string, events: Array<TraceEvent>, total: number, truncated: boolean, };

export type TraceEvent = { "kind": "text", text: string, } | { "kind": "tool", tool: string, summary: string, state: string | null, error: boolean | null, };
