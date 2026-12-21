use mh_protocol::agents::{Agent, State, Status};

pub fn roots(state: &State) -> impl Iterator<Item = &Agent> {
    state.agents.iter().filter(|agent| {
        agent
            .parent
            .as_ref()
            .is_none_or(|parent| state.agents.iter().all(|a| &a.id != parent))
    })
}

pub fn descendants<'a>(state: &'a State, root: &str) -> Vec<&'a Agent> {
    fn collect<'a>(state: &'a State, root: &str, parent: &str, found: &mut Vec<&'a Agent>) {
        for agent in &state.agents {
            let child = agent.parent.as_deref() == Some(parent) && agent.id != root;
            if child && found.iter().all(|a| a.id != agent.id) {
                found.push(agent);
                collect(state, root, &agent.id, found);
            }
        }
    }
    let mut found = Vec::new();
    collect(state, root, root, &mut found);
    found
}

pub fn waits_for_owner(state: &State, root: &str) -> bool {
    descendants(state, root)
        .iter()
        .any(|agent| agent.status == Status::Gate)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(agents: Vec<&Agent>) -> Vec<&str> {
        agents.into_iter().map(|a| a.id.as_str()).collect()
    }

    fn state(change: impl FnOnce(&mut State)) -> State {
        let mut state = mh_fixtures::demo().agents;
        change(&mut state);
        state
    }

    fn agent<'a>(state: &'a mut State, id: &str) -> &'a mut Agent {
        state.agents.iter_mut().find(|a| a.id == id).unwrap()
    }

    #[test]
    fn a_subagent_of_a_subagent_stays_under_the_same_root() {
        let state = state(|s| agent(s, "vera").parent = Some("duna".into()));
        assert_eq!(ids(descendants(&state, "milo")), ["duna", "vera", "rolo"]);
        assert_eq!(roots(&state).count(), 10);
    }

    #[test]
    fn an_agent_whose_parent_left_becomes_a_root() {
        let state = state(|s| s.agents.retain(|a| a.id != "sora"));
        assert!(roots(&state).any(|a| a.id == "vera"));
    }

    #[test]
    fn a_parent_cycle_ends() {
        let state = state(|s| agent(s, "milo").parent = Some("rolo".into()));
        assert_eq!(ids(descendants(&state, "milo")), ["duna", "rolo"]);
    }

    #[test]
    fn a_gate_below_an_agent_waits_for_the_owner() {
        let state = state(|s| agent(s, "duna").status = Status::Gate);
        assert!(waits_for_owner(&state, "milo"));
        assert!(!waits_for_owner(&state, "sora"));
    }
}
