use super::*;

#[test]
fn method_not_allowed_is_405() {
    let e = Error::from(auth::Error::MethodNotAllowed {
        methods: "GET".into(),
    });
    assert_eq!(e.kind().http_status(), 405);
}

#[test]
fn saving_preparation_while_in_progress_is_409() {
    let proposal = Error::from(orquesta_engine::Error::Preparation(
        orquesta_engine::preparation::Error::ProposalRunning { id: "A".into() },
    ));
    assert_eq!(proposal.kind().http_status(), 409, "{proposal}");

    for source in [
        orquesta_engine::Error::from(orquesta_engine::job::Error::JobInProgress {
            id: "A".into(),
            step: orquesta_engine::job::Operation::New,
            origin: "ui".into(),
            ago: "1s".into(),
            pid: 1,
        }),
        orquesta_engine::Error::from(orquesta_engine::job::Error::StepInProgress {
            id: "A".into(),
        }),
    ] {
        let e = Error::from(source);
        assert_eq!(e.kind().http_status(), 409, "{e}");
    }
}

#[test]
fn same_core_error_gives_same_state_whatever_the_source() {
    let mk = || orquesta_core::Error::Io {
        path: "x".into(),
        source: std::io::Error::other("y"),
    };
    let direct = Error::Core(mk());
    let by_engine = Error::Engine(Box::new(orquesta_engine::Error::Core(mk())));
    assert_eq!(direct.kind().http_status(), 500);
    assert_eq!(direct.kind().http_status(), by_engine.kind().http_status());
}

fn io(kind: std::io::ErrorKind) -> orquesta_core::Error {
    orquesta_core::Error::Io {
        path: "x".into(),
        source: std::io::Error::from(kind),
    }
}

#[test]
fn named_wrapper_keeps_kind_of_what_it_wraps() {
    use std::io::ErrorKind::{NotFound, PermissionDenied};
    let decisions = |k| {
        Error::from(orquesta_engine::Error::from(
            orquesta_engine::decisions::error::Error::DecisionsIo {
                id: "t".into(),
                source: Box::new(orquesta_engine::Error::Core(io(k))),
            },
        ))
    };
    assert_eq!(decisions(PermissionDenied).kind().http_status(), 500);
    // Since 8r (A9) the core does not classify a missing file: it is internal, and the wrapper
    // keeps that class just as it does for any other I/O failure.
    assert_eq!(decisions(NotFound).kind().http_status(), 500);

    let in_step = Error::Domain(
        orquesta_domain::CombinationError::InStep {
            step: "p".into(),
            cause: Box::new(orquesta_domain::Error::Core(io(PermissionDenied))),
        }
        .into(),
    );
    assert_eq!(in_step.kind().http_status(), 500);

    let plan = Error::from(orquesta_engine::job::Error::PlanUnreadable {
        path: "c.yaml".into(),
        source: Box::new(orquesta_engine::Error::Core(io(PermissionDenied))),
    });
    assert_eq!(plan.kind().http_status(), 500);

    let proposal = Error::from(orquesta_engine::Error::from(
        orquesta_engine::cases::Error::PlanProposal {
            halt: Box::new(orquesta_engine::job::Halt::failure(
                orquesta_env::Error::DockerNotRunnable {
                    source: std::io::Error::other("y"),
                },
            )),
        },
    ));
    assert_eq!(proposal.kind().http_status(), 503);
}

#[test]
fn several_errors_together_classified_by_worst() {
    let several = Error::Domain(orquesta_domain::Error::Several {
        problems: vec![
            orquesta_domain::CombinationError::CombinationWithoutSteps.into(),
            orquesta_domain::Error::Core(io(std::io::ErrorKind::PermissionDenied)),
        ],
    });
    assert_eq!(several.kind().http_status(), 500);
    let data_only = Error::Domain(orquesta_domain::Error::Several {
        problems: vec![orquesta_domain::CombinationError::CombinationWithoutSteps.into()],
    });
    assert_eq!(data_only.kind().http_status(), 400);
}

#[test]
fn view_preparation_keeps_leased() {
    let e = Error::from(views::Error::Preparation {
        source: Box::new(orquesta_engine::Error::from(
            orquesta_engine::job::Error::StepInProgress { id: "A".into() },
        )),
    });
    assert_eq!(e.kind().http_status(), 409);
}

#[test]
fn task_by_missing_file_is_404_and_not_500() {
    let e = Error::from(orquesta_engine::Error::from(
        orquesta_engine::cases::Error::CannotRead {
            path: "typo.md".into(),
            source: std::io::Error::from(std::io::ErrorKind::NotFound),
        },
    ));
    assert_eq!(e.kind().http_status(), 404);
}

#[test]
fn project_not_in_workspace_is_404() {
    let e = Error::from(operations::Error::ProjectNotFound {
        project: "p".into(),
    });
    assert_eq!(e.kind().http_status(), 404);
}

#[test]
fn same_environment_error_gives_same_state_whatever_the_source() {
    let mk = || orquesta_env::Error::CouldNotExecute {
        program: "docker".into(),
        source: std::io::Error::other("y"),
    };
    let direct = Error::Environment(mk());
    let by_engine = Error::Engine(Box::new(orquesta_engine::Error::Environment(mk())));
    assert_eq!(direct.kind().http_status(), 503);
    assert_eq!(direct.kind().http_status(), by_engine.kind().http_status());
}
