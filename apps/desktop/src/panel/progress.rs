use mh_i18n::Lang;
use mh_protocol::UnixMs;
use mh_protocol::agents::{Agent, Inspector, PlanStepStatus, State as AgentsState, Status};
use mh_protocol::chat::{ChiefSubagent, SubagentRunStatus};

use super::{texts, time};
use crate::ui::{ProgressStep, StepState, SubagentItem, SubagentItemState};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SubagentsModel {
    pub label: String,
    pub title: String,
    pub active_count: usize,
    pub any_failed: bool,
    pub items: Vec<SubagentItem>,
}

fn format_elapsed_ms(ms: i64) -> String {
    let seconds = ms.max(0) / 1000;
    match seconds / 60 {
        0 => format!("{seconds}s"),
        minutes if minutes < 60 => format!("{minutes}m {:02}s", seconds % 60),
        minutes => format!("{}h {:02}m", minutes / 60, minutes % 60),
    }
}

pub fn build_subagents(
    lang: Lang,
    parent_id: &str,
    agents: &AgentsState,
    now: UnixMs,
) -> Option<SubagentsModel> {
    let mut subs: Vec<&Agent> = agents.subagents(parent_id).collect();
    if subs.is_empty() {
        return None;
    }
    subs.sort_by(|a, b| {
        let a_active = !matches!(a.status, Status::Planning | Status::Running);
        let b_active = !matches!(b.status, Status::Planning | Status::Running);
        a_active
            .cmp(&b_active)
            .then_with(|| a.started_at.cmp(&b.started_at))
            .then_with(|| a.id.cmp(&b.id))
    });
    let active_count = subs
        .iter()
        .filter(|a| matches!(a.status, Status::Planning | Status::Running))
        .count();
    let any_failed = subs.iter().any(|a| a.status == Status::Failed);
    let items: Vec<SubagentItem> = subs
        .iter()
        .map(|sub| {
            let status = match sub.status {
                Status::Planning | Status::Running => SubagentItemState::Running,
                Status::Done => SubagentItemState::Done,
                Status::Gate => SubagentItemState::Gate,
                Status::Failed => SubagentItemState::Failed,
            };
            let detail = match sub.status {
                Status::Planning | Status::Running => Some(
                    sub.activity
                        .as_ref()
                        .map(|a| texts::activity_short(lang, a))
                        .unwrap_or_else(|| texts::SUBAGENT_WORKING.get(lang).to_owned()),
                ),
                Status::Done => Some(texts::SUBAGENT_DONE.get(lang).to_owned()),
                Status::Gate => Some(texts::SUBAGENT_GATE.get(lang).to_owned()),
                Status::Failed => Some(texts::SUBAGENT_FAILED.get(lang).to_owned()),
            };
            SubagentItem {
                id: sub.id.clone(),
                name: sub.name.clone(),
                task: sub.task.clone(),
                status,
                detail,
                elapsed: Some(time::elapsed(sub, now)),
            }
        })
        .collect();
    Some(SubagentsModel {
        label: texts::subagents_pill_label(lang, active_count, items.len()),
        title: texts::subagents_popover_title(lang, active_count, items.len()),
        active_count,
        any_failed,
        items,
    })
}

pub fn build_chief_subagents(
    lang: Lang,
    subagents: &[ChiefSubagent],
    now: UnixMs,
) -> Option<SubagentsModel> {
    if subagents.is_empty() {
        return None;
    }
    let mut subs: Vec<&ChiefSubagent> = subagents.iter().collect();
    subs.sort_by(|a, b| {
        let a_active = a.status != SubagentRunStatus::Running;
        let b_active = b.status != SubagentRunStatus::Running;
        a_active
            .cmp(&b_active)
            .then_with(|| a.started_at.cmp(&b.started_at))
            .then_with(|| a.id.cmp(&b.id))
    });
    let active_count = subs
        .iter()
        .filter(|s| s.status == SubagentRunStatus::Running)
        .count();
    let any_failed = subs.iter().any(|s| s.status == SubagentRunStatus::Failed);
    let items: Vec<SubagentItem> = subs
        .iter()
        .map(|sub| {
            let status = match sub.status {
                SubagentRunStatus::Running => SubagentItemState::Running,
                SubagentRunStatus::Done => SubagentItemState::Done,
                SubagentRunStatus::Failed => SubagentItemState::Failed,
            };
            let detail = match sub.status {
                SubagentRunStatus::Running => Some(
                    sub.activity
                        .as_ref()
                        .map(|a| texts::activity_short(lang, a))
                        .unwrap_or_else(|| texts::SUBAGENT_WORKING.get(lang).to_owned()),
                ),
                SubagentRunStatus::Done => Some(texts::SUBAGENT_DONE.get(lang).to_owned()),
                SubagentRunStatus::Failed => Some(texts::SUBAGENT_FAILED.get(lang).to_owned()),
            };
            let elapsed = (sub.started_at > 0)
                .then(|| format_elapsed_ms(sub.finished_at.unwrap_or(now) - sub.started_at));
            SubagentItem {
                id: sub.id.clone(),
                name: sub.name.clone(),
                task: sub.task.clone(),
                status,
                detail,
                elapsed,
            }
        })
        .collect();
    Some(SubagentsModel {
        label: texts::subagents_pill_label(lang, active_count, items.len()),
        title: texts::subagents_popover_title(lang, active_count, items.len()),
        active_count,
        any_failed,
        items,
    })
}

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
