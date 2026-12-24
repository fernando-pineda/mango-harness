use mh_i18n::Lang;
use mh_protocol::agents::{Agent, Inspector, PlanStepStatus, State as AgentsState, Status};

use super::texts;
use crate::ui::{ProgressStep, StepState};

#[derive(Clone, Debug, PartialEq)]
pub struct AgentProgressModel {
    pub label: String,
    pub pct: f32,
    pub done: bool,
    pub steps: Vec<ProgressStep>,
}

pub fn short_label(lang: Lang, agent: &Agent) -> Option<String> {
    if matches!(agent.status, Status::Done) {
        return Some(texts::ALL_STEPS_COMPLETED.get(lang).to_owned());
    }
    let plan_steps: Vec<_> = agent
        .plan
        .iter()
        .filter(|step| !step.title.trim().is_empty())
        .collect();
    if !plan_steps.is_empty() {
        let remaining = plan_steps
            .iter()
            .filter(|step| step.status != PlanStepStatus::Completed)
            .count();
        return Some(if remaining == 0 {
            texts::ALL_STEPS_COMPLETED.get(lang).to_owned()
        } else {
            texts::steps_left(lang, remaining)
        });
    }
    if let Some(Inspector::Gate(gate)) = &agent.inspector
        && !gate.facts.is_empty()
    {
        return Some(texts::steps_left(lang, gate.facts.len()));
    }
    if let Some(pct) = agent.progress {
        let clamped = pct.min(100);
        if clamped >= 100 {
            return Some(texts::ALL_STEPS_COMPLETED.get(lang).to_owned());
        }
        return Some(format!("{clamped}%"));
    }
    match agent.status {
        Status::Planning | Status::Running => Some(texts::STATUS_IN_PROGRESS.get(lang).to_owned()),
        Status::Gate => Some(texts::STATUS_NEEDS_REVIEW.get(lang).to_owned()),
        Status::Failed => Some(texts::STATUS_FAILED.get(lang).to_owned()),
        Status::Done => Some(texts::ALL_STEPS_COMPLETED.get(lang).to_owned()),
    }
}

pub fn build(
    lang: Lang,
    agent: &Agent,
    _agents: &AgentsState,
    demo_steps: Option<&[ProgressStep]>,
) -> Option<AgentProgressModel> {
    let steps: Vec<ProgressStep> = if let Some(steps) = demo_steps.filter(|s| !s.is_empty()) {
        steps.to_vec()
    } else if !agent.plan.is_empty() {
        agent
            .plan
            .iter()
            .filter(|step| !step.title.trim().is_empty())
            .map(|step| ProgressStep {
                label: step.title.clone(),
                state: match step.status {
                    PlanStepStatus::Completed => StepState::Done,
                    PlanStepStatus::InProgress => StepState::Active,
                    PlanStepStatus::Pending => StepState::Pending,
                },
            })
            .collect()
    } else {
        return None;
    };

    if steps.is_empty() {
        return None;
    }

    let done_count = steps.iter().filter(|s| s.state == StepState::Done).count();
    let remaining = steps.len().saturating_sub(done_count);
    let done = remaining == 0 || agent.status == Status::Done;
    let pct = if done {
        1.0
    } else {
        (done_count as f32 / steps.len() as f32).clamp(0.18, 0.96)
    };
    let label = if done {
        texts::ALL_STEPS_COMPLETED.get(lang).to_owned()
    } else {
        texts::steps_left(lang, remaining)
    };

    Some(AgentProgressModel {
        label,
        pct,
        done,
        steps,
    })
}

#[cfg(test)]
mod tests {
    use mh_protocol::agents::{PlanStep, PlanStepStatus};
    use mh_protocol::chat::{ActivityKind, ChiefActivity};

    use super::*;

    #[test]
    fn hides_when_no_real_plan_steps_even_with_activity_and_subagents() {
        let mut state = mh_fixtures::demo().agents;
        let milo = state.agents.iter_mut().find(|a| a.id == "milo").unwrap();
        milo.plan.clear();
        milo.status = Status::Running;
        milo.activity = Some(ChiefActivity {
            kind: ActivityKind::Reading,
            target: Some("progress.rs".into()),
        });
        let milo = state.agents.iter().find(|a| a.id == "milo").unwrap();
        assert!(state.subagents("milo").count() > 0);
        assert_eq!(build(Lang::En, milo, &state, None), None);
    }

    #[test]
    fn shows_only_real_plan_steps_and_never_mixes_subagents() {
        let mut state = mh_fixtures::demo().agents;
        let milo = state.agents.iter_mut().find(|a| a.id == "milo").unwrap();
        milo.status = Status::Running;
        milo.plan = vec![
            PlanStep {
                title: "Read docs".into(),
                status: PlanStepStatus::Completed,
            },
            PlanStep {
                title: "Implement CLI".into(),
                status: PlanStepStatus::InProgress,
            },
            PlanStep {
                title: "Run checks".into(),
                status: PlanStepStatus::Pending,
            },
        ];
        let milo = state.agents.iter().find(|a| a.id == "milo").unwrap();
        let model = build(Lang::En, milo, &state, None).unwrap();
        assert!(!model.done);
        assert_eq!(model.label, "2 steps left");
        assert_eq!(
            model.steps,
            vec![
                ProgressStep {
                    label: "Read docs".into(),
                    state: StepState::Done,
                },
                ProgressStep {
                    label: "Implement CLI".into(),
                    state: StepState::Active,
                },
                ProgressStep {
                    label: "Run checks".into(),
                    state: StepState::Pending,
                },
            ]
        );
    }
}
