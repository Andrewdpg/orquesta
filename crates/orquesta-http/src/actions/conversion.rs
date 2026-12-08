//! Converts an API request into its engine use case.
//!
//! Each endpoint maps to a variant of `Action` (its public shape), validates it and turns it into a
//! call to `orquesta_engine::cases`.

use super::action::Action;
use super::types::{
    AddStepRequest, ApproveRequest, CatchUpRequest, CloseRequest, DecideRequest, FixRequest,
    FollowUpRequest, LinkRequest, ModuleRequest, NewJobRequest, PauseRequest, PreparePropose,
    RecreateService, RejectRequest, ResearchRequest, ReviewRequest, RunRequest,
};
use super::validation::{
    optional_harness, parse_job_id, question, request_output, required_job_id, task,
};
use super::{adopt_scope, baselines, reopen, rounds, scope, scope_ack};
use orquesta_domain::baselines::Outcome;
use orquesta_domain::job::Stage;
use orquesta_domain::scope::Scope;
use orquesta_engine::JobId;
use orquesta_engine::cases;
use orquesta_engine::job::Halt;
use orquesta_env::environment::Environment;
use orquesta_owner::operation::Registry;

use crate::error::R;
use orquesta_core::{Discard, Discardable, Locale, Text};
use std::sync::Arc;

/// An action already validated and ready to run on the operation's thread. The `match` in `prepare`
/// builds the corresponding `cases::X` and captures it; there is no intermediate enum that repeats the
/// verb catalog.
pub(crate) type Execution = Box<
    dyn FnOnce(
            &Environment,
            &Arc<Registry>,
            &[orquesta_domain::links::Origin],
        ) -> Result<(Text, Option<JobId>), Halt>
        + Send,
>;

/// A request rule that the case validates. Its error is the engine's, which HTTP classifies as an
/// invalid request (400), like the rest of the rejections in `prepare`.
fn rule(r: Result<(), cases::Error>) -> R<()> {
    r.map_err(|e| orquesta_engine::Error::from(e).into())
}

/// The origins already checked go back to their raw text (`trabajo@ruta`): this is how the case
/// receives them, and it resolves them when running.
fn raw_values(origins: &[orquesta_domain::links::Origin]) -> Vec<String> {
    origins
        .iter()
        .map(|o| format!("{}@{}", o.job, o.root))
        .collect()
}

/// Converts and validates the UI request, and leaves the case built. The request's rules are
/// validated by the case (`validate`); here stay the wire shape and the order of the errors. The
/// origins are resolved afterwards, in `launch`, so that a missing field wins over an invalid origin.
/// A single `match` over all variants: adding a variant forces deciding here how it is prepared.
pub(crate) fn prepare(action: &Action) -> R<Execution> {
    Ok(match action {
        Action::NewJob(r) => prepare_new(r)?,
        Action::Approve(r) => prepare_approve(r)?,
        Action::Reject(r) => prepare_reject(r)?,
        Action::RunJob(r) | Action::Resume(r) => prepare_run(r)?,
        Action::Review(r) => prepare_review(r)?,
        Action::Fix(r) => prepare_fix(r)?,
        Action::FollowUp(r) => prepare_continue(r)?,
        Action::CatchUp(r) => prepare_catch_up(r)?,
        Action::AddStep(r) => prepare_add(r)?,
        Action::Module(r) => prepare_module(r)?,
        Action::Scope(r) => scope::prepare_scope(r)?,
        Action::AdoptScope(r) => adopt_scope::prepare_adopt_scope(r)?,
        Action::ScopeAck(r) => scope_ack::prepare_scope_ack(r)?,
        Action::AcceptBase(r) => baselines::prepare_accept_base(r)?,
        Action::Rounds(r) => rounds::prepare(r)?,
        Action::Link(r) => prepare_link(r)?,
        Action::CheckBaselines(r) => baselines::prepare_check(r)?,
        Action::Decide(r) => prepare_decide(r)?,
        Action::ResearchQuestion(r) => prepare_research(r)?,
        Action::Pause(r) => prepare_pause(r)?,
        Action::Close(r) => prepare_close(r)?,
        Action::Reopen(r) => reopen::prepare(r)?,
        Action::PreparePropose(r) => prepare_propose(r)?,
        Action::PrepareTest(_) => prepare_test(),
        Action::RecreateService(r) => prepare_recreate_service(r)?,
    })
}

fn prepare_new(r: &NewJobRequest) -> R<Execution> {
    let NewJobRequest {
        id,
        task: request,
        module,
        plan,
        harness,
        model,
        writes,
        context,
        max_cost,
        ..
    } = r;
    let (plan, max_cost) = (*plan, *max_cost);
    let id = id
        .as_deref()
        .ok_or(crate::error::actions::Error::MissingJobId)?;
    super::validation::parse_job_id(id)?;
    // The plan rule goes before the task and the harness, as always.
    if r.intent.is_none() && !r.options.is_empty() {
        return Err(orquesta_engine::Error::from(cases::error::Error::OptionsWithoutIntent).into());
    }
    let shape = cases::Shape::new(
        plan,
        r.intent.clone().map(|name| (name, r.options.clone())),
        (!writes.is_empty()).then(|| writes.clone()),
        (!context.is_empty()).then(|| context.clone()),
    )
    .map_err(orquesta_engine::Error::from)?;
    let scope = Scope::default()
        .changed(&r.scope_inside, &r.scope_outside, &r.scope_context)
        .map_err(orquesta_engine::Error::from)?;
    let case = cases::NewJob {
        id: id.to_string(),
        task: cases::Task::Request(task(request)?),
        harness: optional_harness(harness)?,
        model: model.clone(),
        module: module.clone(),
        scope,
        shape,
        max_cost,
        require_verification: r.require_verification,
        origins: Vec::new(),
    };
    let id = parse_job_id(&case.id)?;
    let intent = r.intent.clone();
    Ok(Box::new(move |environment, registry, origins| {
        let case = cases::NewJob {
            origins: raw_values(origins),
            ..case
        };
        let outcome = case.execute(environment).map_err(|e| *e.halt)?;
        annotate(environment, registry, |d| d.run = outcome.run.clone());
        let message = super::new_intent::message(&id, intent.as_deref(), &outcome);
        Ok((message, Some(id.clone())))
    }))
}

fn prepare_approve(r: &ApproveRequest) -> R<Execution> {
    let ApproveRequest {
        job,
        seen,
        confirm_models,
        ..
    } = r;
    let (seen, confirm_models) = (*seen, *confirm_models);
    let case = cases::Approve {
        job: required_job_id(job)?,
        seen,
        confirm_models,
    };
    let job = case.job.clone();
    Ok(Box::new(move |environment, _server, _origins| {
        let stage = case.execute(environment).map_err(Halt::failure)?;
        let message = if stage == Stage::Ready {
            Text::new(
                "the combination is ready to run",
                "la combinación quedó lista para correr",
            )
        } else {
            Text::new("approved", "aprobado")
        };
        Ok((message, Some(job.clone())))
    }))
}

fn prepare_reject(r: &RejectRequest) -> R<Execution> {
    let RejectRequest { job, reason, .. } = r;
    let case = cases::Reject {
        job: required_job_id(job)?,
        reason: reason.as_deref().unwrap_or("").to_string(),
    };
    rule(case.validate())?;
    let job = case.job.clone();
    Ok(Box::new(move |environment, _server, _origins| {
        case.execute(environment).map_err(Halt::failure)?;
        Ok((
            Text::new("rejection recorded", "rechazo registrado"),
            Some(job.clone()),
        ))
    }))
}

/// Leaves in the operation what the case left besides the message (see `OperationDetail`).
pub(super) fn annotate(
    environment: &Environment,
    registry: &Arc<Registry>,
    f: impl FnOnce(&mut orquesta_owner::operation::OperationDetail),
) {
    if let Some(op) = environment.origin.operation() {
        registry.annotate(op, f);
    }
}

fn prepare_run(r: &RunRequest) -> R<Execution> {
    let RunRequest {
        job,
        parallel,
        reason,
        max_cost,
        ..
    } = r;
    let (parallel, max_cost) = (*parallel, *max_cost);
    let case = cases::RunJob {
        job: required_job_id(job)?,
        parallel,
        max_cost,
        reason: reason.clone(),
    };
    rule(case.validate())?;
    let job = case.job.clone();
    Ok(Box::new(move |environment, registry, _origins| {
        let run = case.execute(environment)?;
        annotate(environment, registry, |d| d.run = Some(run.clone()));
        Ok((
            Text::new(
                format!("full run in {}s", run.seconds),
                format!("corrida completa en {}s", run.seconds),
            ),
            Some(job.clone()),
        ))
    }))
}

fn prepare_review(r: &ReviewRequest) -> R<Execution> {
    let ReviewRequest {
        job,
        harness,
        model,
        focus,
        seen,
        max_cost,
        ..
    } = r;
    let (seen, max_cost) = (*seen, *max_cost);
    let job = required_job_id(job)?;
    // The focus is validated before the harness, as always: the harness is read afterwards.
    let requested_harness = optional_harness(harness);
    let case = cases::Review {
        job: job.clone(),
        harness: requested_harness
            .as_ref()
            .discard(Discard::NotTheShape)
            .copied()
            .flatten(),
        model: model.clone(),
        focus: focus.clone().map(cases::Task::Request),
        seen,
        max_cost,
    };
    rule(case.validate())?;
    let case = cases::Review {
        harness: requested_harness?,
        ..case
    };
    let job = case.job.clone();
    Ok(Box::new(move |environment, registry, _origins| {
        let review = case.execute(environment)?;
        annotate(environment, registry, |d| {
            d.run = Some(review.run.clone());
            d.path = Some(review.path.to_string());
        });
        Ok((
            Text::new(
                format!(
                    "review finished in {}s; {}",
                    review.run.seconds, review.path
                ),
                format!(
                    "revisión terminada en {}s; {}",
                    review.run.seconds, review.path
                ),
            ),
            Some(job.clone()),
        ))
    }))
}

fn prepare_fix(r: &FixRequest) -> R<Execution> {
    let FixRequest {
        job,
        harness,
        model,
        message,
        decision,
        seen,
        max_cost,
        ..
    } = r;
    let (seen, max_cost) = (*seen, *max_cost);
    let case = cases::Fix {
        job: required_job_id(job)?,
        harness: optional_harness(harness)?,
        model: model.clone(),
        message: message.clone(),
        decision: decision.clone(),
        seen,
        max_cost,
    };
    rule(case.validate())?;
    let job = case.job.clone();
    Ok(Box::new(move |environment, registry, _origins| {
        let run = case.execute(environment)?;
        annotate(environment, registry, |d| d.run = Some(run.clone()));
        Ok((
            Text::new(
                format!("fix finished in {}s", run.seconds),
                format!("corrección terminada en {}s", run.seconds),
            ),
            Some(job.clone()),
        ))
    }))
}

fn prepare_continue(r: &FollowUpRequest) -> R<Execution> {
    let FollowUpRequest {
        job,
        harness,
        model,
        message,
        seen,
        max_cost,
        ..
    } = r;
    let (seen, max_cost) = (*seen, *max_cost);
    let case = cases::FollowUp {
        job: required_job_id(job)?,
        harness: optional_harness(harness)?,
        model: model.clone(),
        message: message.clone(),
        seen,
        max_cost,
    };
    let job = case.job.clone();
    Ok(Box::new(move |environment, registry, _origins| {
        let run = case.execute(environment)?;
        annotate(environment, registry, |d| d.run = Some(run.clone()));
        Ok((
            Text::new(
                format!("the author continued for {}s", run.seconds),
                format!("el autor siguió en {}s", run.seconds),
            ),
            Some(job.clone()),
        ))
    }))
}

fn prepare_catch_up(r: &CatchUpRequest) -> R<Execution> {
    let CatchUpRequest {
        job,
        harness,
        model,
        seen,
        max_cost,
        ..
    } = r;
    let (seen, max_cost) = (*seen, *max_cost);
    let case = cases::CatchUp {
        job: required_job_id(job)?,
        harness: optional_harness(harness)?,
        model: model.clone(),
        seen,
        max_cost,
    };
    let job = case.job.clone();
    Ok(Box::new(move |environment, registry, _origins| {
        let run = case.execute(environment)?;
        annotate(environment, registry, |d| d.run = Some(run.clone()));
        Ok((
            Text::new(
                format!("the job caught up in {}s", run.seconds),
                format!("la tarea se puso al día en {}s", run.seconds),
            ),
            Some(job.clone()),
        ))
    }))
}

fn prepare_add(r: &AddStepRequest) -> R<Execution> {
    let AddStepRequest {
        job,
        task: request,
        harness,
        model,
        max_cost,
        ..
    } = r;
    let (max_cost,) = (*max_cost,);
    let case = cases::AddStep {
        job: required_job_id(job)?,
        task: cases::Task::Request(task(request)?),
        harness: optional_harness(harness)?,
        model: model.clone(),
        max_cost,
    };
    let job = case.job.clone();
    Ok(Box::new(move |environment, _server, _origins| {
        case.execute(environment)?;
        Ok((
            Text::new(
                format!("`{job}` has new steps to review and approve"),
                format!("`{job}` tiene pasos nuevos para revisar y aprobar"),
            ),
            Some(job.clone()),
        ))
    }))
}

fn prepare_module(r: &ModuleRequest) -> R<Execution> {
    let ModuleRequest { job, module, .. } = r;
    let case = cases::Module {
        job: required_job_id(job)?,
        module: module.clone(),
    };
    let job = case.job.clone();
    let module = case.module.clone();
    Ok(Box::new(move |environment, _server, _origins| {
        case.execute(environment).map_err(Halt::failure)?;
        let message = match module.as_deref().map(str::trim).filter(|m| !m.is_empty()) {
            Some(m) => Text::new(
                format!("`{job}` is now in module {m}"),
                format!("`{job}` quedó en el módulo {m}"),
            ),
            None => Text::new(
                format!("`{job}` is now without a module"),
                format!("`{job}` quedó sin módulo"),
            ),
        };
        Ok((message, Some(job.clone())))
    }))
}

fn prepare_link(r: &LinkRequest) -> R<Execution> {
    let LinkRequest { job, keep_base, .. } = r;
    if r.part_of.is_empty() {
        return Err(crate::error::actions::Error::MissingPartOf.into());
    }
    let case = cases::Link {
        job: required_job_id(job)?,
        origins: Vec::new(),
        keep_base: *keep_base,
    };
    let job = case.job.clone();
    Ok(Box::new(move |environment, _server, origins| {
        let case = cases::Link {
            origins: raw_values(origins),
            ..case
        };
        let keep_base = case.keep_base;
        let list = origins
            .iter()
            .map(|o| o.job.clone())
            .collect::<Vec<_>>()
            .join(", ");
        case.execute(environment).map_err(Halt::failure)?;
        let message = if keep_base {
            Text::new(
                format!("`{job}` keeps its base: {list} taken as seen"),
                format!("`{job}` conserva su base: {list} quedó como visto"),
            )
        } else {
            Text::new(
                format!("`{job}` now starts from {list}"),
                format!("`{job}` parte ahora de {list}"),
            )
        };
        Ok((message, Some(job.clone())))
    }))
}

fn prepare_decide(r: &DecideRequest) -> R<Execution> {
    let DecideRequest {
        job,
        question: requested_question,
        output,
        text,
        level,
        ..
    } = r;
    let case = cases::Decide {
        job: required_job_id(job)?,
        question: question(requested_question)?,
        output: request_output(output, text, level)?,
    };
    case.validate().map_err(crate::error::Error::from)?;
    let job = case.job.clone();
    Ok(Box::new(move |environment, registry, _origins| {
        let effect = case.execute(environment).map_err(Halt::failure)?;
        annotate(environment, registry, |d| d.effect = Some(effect));
        Ok((
            Text::new(
                format!(
                    "decision recorded: {}",
                    orquesta_presentation::cli_text::effect_name(effect, Locale::En)
                ),
                format!(
                    "decisión registrada: {}",
                    orquesta_presentation::cli_text::effect_name(effect, Locale::Es)
                ),
            ),
            Some(job.clone()),
        ))
    }))
}

fn prepare_research(r: &ResearchRequest) -> R<Execution> {
    let ResearchRequest {
        job,
        question: requested_question,
        harness,
        model,
        max_cost,
        ..
    } = r;
    let (max_cost,) = (*max_cost,);
    let case = cases::ResearchQuestion {
        job: required_job_id(job)?,
        question: question(requested_question)?,
        harness: optional_harness(harness)?,
        model: model.clone(),
        max_cost,
    };
    let job = case.job.clone();
    Ok(Box::new(move |environment, registry, _origins| {
        let run = case.execute(environment)?;
        annotate(environment, registry, |d| d.run = Some(run.clone()));
        Ok((
            Text::new(
                format!("research finished in {}s", run.seconds),
                format!("investigación terminada en {}s", run.seconds),
            ),
            Some(job.clone()),
        ))
    }))
}

fn prepare_pause(r: &PauseRequest) -> R<Execution> {
    let PauseRequest { job, reason, .. } = r;
    let case = cases::Pause {
        job: required_job_id(job)?,
        reason: reason.clone(),
    };
    rule(case.validate())?;
    let job = case.job.clone();
    Ok(Box::new(move |environment, registry, _origins| {
        let p = case.execute(environment).map_err(Halt::failure)?;
        annotate(environment, registry, |d| {
            d.path = Some(p.display().to_string())
        });
        Ok((
            Text::new(
                format!("pause requested; the request is in {}", p.display()),
                format!("pausa pedida; el pedido quedó en {}", p.display()),
            ),
            Some(job.clone()),
        ))
    }))
}

fn prepare_close(r: &CloseRequest) -> R<Execution> {
    let CloseRequest { job, .. } = r;
    let case = cases::Close {
        job: required_job_id(job)?,
    };
    let job = case.job.clone();
    Ok(Box::new(move |environment, _server, _origins| {
        case.execute(environment).map_err(Halt::failure)?;
        Ok((Text::new("closed", "cerrado"), Some(job.clone())))
    }))
}

fn prepare_propose(r: &PreparePropose) -> R<Execution> {
    let PreparePropose { harness, model, .. } = r;
    let case = cases::PreparePropose {
        harness: optional_harness(harness)?,
        model: model.clone(),
        on_create: None,
    };
    Ok(Box::new(move |environment, server, _origins| {
        let operation = environment
            .origin
            .operation()
            .unwrap_or_default()
            .to_string();
        let server_clone = Arc::clone(server);
        let (id, run) = case
            .on_create(move |id| {
                server_clone.publish_job(&operation, id);
                server_clone.change_message(
                    &operation,
                    Text::new("the agent reads the project", "el agente lee el proyecto"),
                );
            })
            .execute(environment)?;
        annotate(environment, server, |d| d.run = Some(run.clone()));
        Ok((
            Text::new(
                format!("preparation proposal ready ({}s)", run.seconds),
                format!("propuesta de preparación lista ({}s)", run.seconds),
            ),
            Some(id),
        ))
    }))
}

fn prepare_test() -> Execution {
    Box::new(move |environment, server, _origins| {
        let operation = environment
            .origin
            .operation()
            .unwrap_or_default()
            .to_string();
        server.change_message(
            &operation,
            Text::new("preparing the test", "preparando la prueba"),
        );
        let server_clone = Arc::clone(server);
        let r = cases::PrepareTest::default()
            .with_notice(move |step| server_clone.change_message(&operation, step))
            .execute(environment)
            .map_err(Halt::failure)?;
        annotate(environment, server, |d| d.baselines = Some(r.clone()));
        let message = match r {
            Outcome::Pass => Text::new("preparation: pass", "preparación: pasan"),
            Outcome::NotMet { reason, .. } => Text::new(
                format!("preparation: not met: {}", reason.get(Locale::En)),
                format!("preparación: no cumple: {}", reason.get(Locale::Es)),
            ),
            Outcome::CouldNot { reason, .. } => Text::new(
                format!("preparation: could not run: {}", reason.get(Locale::En)),
                format!("preparación: no se pudo correr: {}", reason.get(Locale::Es)),
            ),
        };
        Ok((message, None))
    })
}

fn prepare_recreate_service(r: &RecreateService) -> R<Execution> {
    let RecreateService { service, .. } = r;
    let service = service
        .as_deref()
        .ok_or(crate::error::actions::Error::MissingService)?;
    if service.trim().is_empty() {
        return Err(crate::error::actions::Error::MissingService.into());
    }
    let case = cases::RecreateService {
        service: service.to_string(),
    };
    let service = case.service.clone();
    Ok(Box::new(move |environment, server, _origins| {
        server.change_message(
            environment.origin.operation().unwrap_or_default(),
            Text::new(
                format!("recreating `{service}`"),
                format!("recreando `{service}`"),
            ),
        );
        case.execute(environment).map_err(Halt::failure)?;
        Ok((
            Text::new(
                format!("service `{service}` recreated"),
                format!("servicio `{service}` recreado"),
            ),
            None,
        ))
    }))
}
