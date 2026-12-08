use super::area_agent;
use orquesta_domain::harness::Harness;
use orquesta_domain::research::{Area, AreaAgent, Decision};

fn area(agent: Option<AreaAgent>) -> Area {
    Area {
        name: "pricing".into(),
        decision: Decision::Research,
        why: String::new(),
        questions: vec!["How much?".into()],
        from: Vec::new(),
        agent,
    }
}

#[test]
fn an_area_without_agent_runs_with_the_one_of_the_step() {
    let a = area(None);
    assert_eq!(
        area_agent(&a, (Harness::Claude, "step-model")),
        (Harness::Claude, "step-model")
    );
}

#[test]
fn an_area_with_a_model_runs_with_it_and_the_harness_the_name_belongs_to() {
    let a = area(Some(AreaAgent {
        harness: None,
        model: " claude-haiku-5-5 ".into(),
    }));
    assert_eq!(
        area_agent(&a, (Harness::Opencode, "step-model")),
        (Harness::Claude, "claude-haiku-5-5")
    );
}

#[test]
fn a_harness_the_area_names_wins_and_a_name_that_decides_nothing_keeps_the_steps() {
    let named = area(Some(AreaAgent {
        harness: Some(Harness::Agy),
        model: "anything".into(),
    }));
    assert_eq!(
        area_agent(&named, (Harness::Claude, "m")),
        (Harness::Agy, "anything")
    );
    let unknown = area(Some(AreaAgent {
        harness: None,
        model: "vendor/mystery".into(),
    }));
    assert_eq!(
        area_agent(&unknown, (Harness::Opencode, "m")),
        (Harness::Opencode, "vendor/mystery")
    );
}
