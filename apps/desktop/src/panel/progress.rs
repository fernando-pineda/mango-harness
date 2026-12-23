use mh_i18n::Lang;
use mh_protocol::agents::{Agent, Inspector, State as AgentsState, Status};

use super::texts;
use crate::shell::texts as shell_texts;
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
    agents: &AgentsState,
    demo_steps: Option<&[ProgressStep]>,
) -> Option<AgentProgressModel> {
    if let Some(steps) = demo_steps.filter(|s| !s.is_empty()) {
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
        return Some(AgentProgressModel {
            label,
            pct,
            done,
            steps: steps.to_vec(),
        });
    }

    let mut steps = Vec::new();
    let children: Vec<&Agent> = agents.subagents(&agent.id).collect();
    if !children.is_empty() {
        for child in children {
            let state = match child.status {
                Status::Done => StepState::Done,
                Status::Running | Status::Planning => StepState::Active,
                Status::Gate | Status::Failed => StepState::Pending,
            };
            steps.push(ProgressStep {
                label: format!("{} · {}", child.name, child.task),
                state,
            });
        }
    }

    if let Some(inspector) = &agent.inspector {
        match inspector {
            Inspector::Gate(gate) => {
                for fact in &gate.facts {
                    steps.push(ProgressStep {
                        label: fact.text.clone(),
                        state: if agent.status == Status::Done {
                            StepState::Done
                        } else {
                            StepState::Pending
                        },
                    });
                }
            }
            Inspector::Pr(pr) => {
                for file in &pr.files {
                    steps.push(ProgressStep {
                        label: file.path.clone(),
                        state: StepState::Done,
                    });
                }
                if pr.checks_total > 0 {
                    steps.push(ProgressStep {
                        label: texts::task_checks(lang, pr.checks_passed, pr.checks_total),
                        state: if pr.checks_passed >= pr.checks_total {
                            StepState::Done
                        } else {
                            StepState::Active
                        },
                    });
                }
            }
            Inspector::Visual(ev) => {
                for note in &ev.notes {
                    steps.push(ProgressStep {
                        label: note.clone(),
                        state: StepState::Done,
                    });
                }
            }
            Inspector::Task { .. } => {}
        }
    }

    if steps.is_empty() {
        if let Some(activity) = &agent.activity {
            let label = shell_texts::working(lang, &agent.name, Some(activity));
            steps.push(ProgressStep {
                label,
                state: if agent.status == Status::Done {
                    StepState::Done
                } else {
                    StepState::Active
                },
            });
        } else if !agent.task.trim().is_empty() {
            steps.push(ProgressStep {
                label: agent.task.clone(),
                state: match agent.status {
                    Status::Done => StepState::Done,
                    Status::Planning | Status::Running => StepState::Active,
                    Status::Gate | Status::Failed => StepState::Pending,
                },
            });
        }
    }

    if steps.is_empty() {
        return None;
    }

    let done_count = steps.iter().filter(|s| s.state == StepState::Done).count();
    let remaining = steps.len().saturating_sub(done_count);
    let done = agent.status == Status::Done || remaining == 0;
    let pct = if done {
        1.0
    } else if let Some(p) = agent.progress {
        (f32::from(p.min(100)) / 100.0).clamp(0.12, 0.96)
    } else if steps.len() > 1 {
        (done_count as f32 / steps.len() as f32).clamp(0.18, 0.95)
    } else {
        0.35
    };
    let label = if done {
        texts::ALL_STEPS_COMPLETED.get(lang).to_owned()
    } else if steps.len() > 1 {
        texts::steps_left(lang, remaining)
    } else {
        short_label(lang, agent).unwrap_or_else(|| texts::steps_left(lang, remaining))
    };

    Some(AgentProgressModel {
        label,
        pct,
        done,
        steps,
    })
}
