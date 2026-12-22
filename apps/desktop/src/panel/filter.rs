use mh_protocol::agents::{Agent, State, Status};

use super::tree;

pub const PROVIDERS: [&str; 4] = ["anthropic", "google", "openai", "fireworks"];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum StatusFilter {
    #[default]
    All,
    Active,
    Done,
    Gate,
}

impl StatusFilter {
    pub const EVERY: [Self; 4] = [Self::All, Self::Active, Self::Done, Self::Gate];

    pub fn name(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Active => "Active",
            Self::Done => "Done",
            Self::Gate => "Gate",
        }
    }

    pub fn count(self, agents: &State) -> usize {
        tree::roots(agents)
            .filter(|a| self.accepts(a, agents))
            .count()
    }

    pub fn label(self, agents: &State) -> String {
        format!("{} ({})", self.name(), self.count(agents))
    }

    fn accepts(self, agent: &Agent, agents: &State) -> bool {
        match self {
            Self::All => true,
            Self::Active => matches!(agent.status, Status::Running | Status::Planning),
            Self::Done => agent.status == Status::Done,
            Self::Gate => agent.status == Status::Gate || tree::waits_for_owner(agents, &agent.id),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Filter {
    pub status: StatusFilter,
    pub provider: Option<&'static str>,
}

impl Filter {
    pub fn is_set(&self) -> bool {
        *self != Self::default()
    }

    pub fn label(&self, agents: &State) -> String {
        let status = self.status.label(agents);
        match self.provider {
            Some(provider) => format!("{status} · {provider}"),
            None => status,
        }
    }

    pub fn apply<'a>(&self, query: &str, agents: &'a State) -> Vec<&'a Agent> {
        let query = query.trim().to_lowercase();
        let mut shown: Vec<_> = tree::roots(agents)
            .filter(|a| self.status.accepts(a, agents))
            .filter(|a| self.provider.is_none_or(|p| a.provider == p))
            .filter(|a| {
                format!("{} {} {}", a.folder, a.name, a.task)
                    .to_lowercase()
                    .contains(&query)
            })
            .collect();
        shown.sort_by_key(|agent| !StatusFilter::Gate.accepts(agent, agents));
        shown
    }
}

pub fn provider_count(provider: &str, agents: &State) -> usize {
    tree::roots(agents)
        .filter(|a| a.provider == provider)
        .count()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(filter: &Filter, query: &str) -> Vec<String> {
        let agents = mh_fixtures::demo().agents;
        filter
            .apply(query, &agents)
            .into_iter()
            .map(|a| a.id.clone())
            .collect()
    }

    #[test]
    fn status_counts_ignore_subagents() {
        let agents = mh_fixtures::demo().agents;
        let labels = StatusFilter::EVERY.map(|f| f.label(&agents));
        assert_eq!(labels, ["All (10)", "Active (4)", "Done (5)", "Gate (1)"]);
        assert_eq!(PROVIDERS.map(|p| provider_count(p, &agents)), [2, 3, 2, 3]);
    }

    #[test]
    fn active_keeps_running_and_planning_agents() {
        let active = Filter {
            status: StatusFilter::Active,
            provider: None,
        };
        assert_eq!(ids(&active, ""), ["milo", "sora", "beto", "nico"]);
    }

    #[test]
    fn status_provider_and_query_combine() {
        let filter = Filter {
            status: StatusFilter::Active,
            provider: Some("fireworks"),
        };
        assert_eq!(ids(&filter, ""), ["nico"]);
        assert!(ids(&filter, "medstone").is_empty());
        let agents = mh_fixtures::demo().agents;
        assert_eq!(filter.label(&agents), "Active (4) · fireworks");
    }

    #[test]
    fn what_waits_for_the_owner_goes_first_and_the_rest_keeps_its_order() {
        let mut agents = mh_fixtures::demo().agents;
        let order = |agents: &State| -> Vec<String> {
            let shown = Filter::default().apply("", agents);
            shown.into_iter().map(|agent| agent.id.clone()).collect()
        };
        let mut expected = [
            "nori", "tito", "brisa", "milo", "sora", "paco", "kira", "beto", "luma", "nico",
        ];
        assert_eq!(order(&agents), expected);

        let mut helper = agents.agents[9].clone();
        helper.id = "helper".into();
        helper.parent = Some("nico".into());
        helper.status = Status::Gate;
        agents.agents.push(helper);
        expected[1..].rotate_right(1);
        assert_eq!(order(&agents), expected);
    }

    #[test]
    fn query_matches_folder_name_and_task_in_any_case() {
        let all = Filter::default();
        assert_eq!(ids(&all, " MEDSTONE "), ["tito", "sora"]);
        assert_eq!(ids(&all, "luma"), ["luma"]);
        assert_eq!(ids(&all, "webhook"), ["brisa"]);
        assert!(!all.is_set());
    }
}
