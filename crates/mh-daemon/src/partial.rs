use mh_protocol::settings::{Command, State};
use serde::Serialize;
use serde_json::{Value, from_value, to_value};

pub fn complete(mut sent: Value, stored: &State) -> serde_json::Result<Command> {
    let current = match from_value(sent.clone())? {
        Command::SetGeneral(_) => to_value(&stored.general)?,
        Command::SetChief(_) => to_value(&stored.chief)?,
        Command::SetRules(_) => to_value(&stored.rules)?,
        Command::SetBrowser(_) => to_value(&stored.browser)?,
        Command::SetProvider(provider) => find(&stored.providers, |p| p.id == provider.id)?,
        Command::UpsertAgent(agent) => find(&stored.agents, |a| a.id == agent.id)?,
        Command::UpsertProject(project) => find(&stored.projects, |p| p.id == project.id)?,
        command @ (Command::RemoveAgent { .. }
        | Command::RemoveProject { .. }
        | Command::RevokeDevice { .. }) => {
            return Ok(command);
        }
    };
    let data = &mut sent["data"];
    *data = merge(current, data.take());
    from_value(sent)
}

fn find<T: Serialize>(items: &[T], wanted: impl Fn(&T) -> bool) -> serde_json::Result<Value> {
    to_value(items.iter().find(|item| wanted(item)))
}

fn merge(stored: Value, sent: Value) -> Value {
    match (stored, sent) {
        (Value::Object(mut merged), Value::Object(sent)) => {
            for (key, value) in sent {
                let value = match merged.remove(&key) {
                    Some(stored) => merge(stored, value),
                    None => value,
                };
                merged.insert(key, value);
            }
            Value::Object(merged)
        }
        (_, sent) => sent,
    }
}

#[cfg(test)]
mod tests {
    use mh_protocol::settings::{Project, Theme};
    use serde_json::json;

    use super::*;

    fn stored() -> State {
        State {
            projects: vec![Project {
                id: "kinal-web".into(),
                name: "Kinal web".into(),
                path: "~/code/kinal-web".into(),
                instructions: "# Kinal".into(),
            }],
            ..mh_store::default_settings()
        }
    }

    fn send(kind: &str, data: Value) -> Command {
        complete(json!({ "type": kind, "data": data }), &stored()).unwrap()
    }

    #[test]
    fn a_field_the_client_did_not_send_keeps_its_value() {
        let mut general = stored().general;
        general.theme = Theme::Light;
        assert_eq!(
            send("set_general", json!({ "theme": "light" })),
            Command::SetGeneral(general)
        );

        let mut chief = stored().chief;
        chief.self_learning.enabled = false;
        assert_eq!(
            send(
                "set_chief",
                json!({ "self_learning": { "enabled": false } })
            ),
            Command::SetChief(chief)
        );

        let mut rules = stored().rules;
        rules.text = String::new();
        assert_eq!(
            send("set_rules", json!({ "text": "" })),
            Command::SetRules(rules)
        );

        let mut browser = stored().browser;
        browser.home_url = "https://kinal.mx".into();
        assert_eq!(
            send("set_browser", json!({ "home_url": "https://kinal.mx" })),
            Command::SetBrowser(browser)
        );

        let mut provider = stored().providers[1].clone();
        provider.default_model = "gemini-3-flash".into();
        assert_eq!(
            send(
                "set_provider",
                json!({ "id": provider.id, "default_model": "gemini-3-flash" })
            ),
            Command::SetProvider(provider)
        );

        let mut project = stored().projects[0].clone();
        project.name = "Kinal".into();
        assert_eq!(
            send(
                "upsert_project",
                json!({ "id": "kinal-web", "name": "Kinal" })
            ),
            Command::UpsertProject(project)
        );
    }

    #[test]
    fn a_new_project_takes_defaults() {
        let project = Project {
            id: "shield".into(),
            path: "~/code/shield".into(),
            ..Project::default()
        };
        assert_eq!(
            send(
                "upsert_project",
                json!({ "id": "shield", "path": "~/code/shield" })
            ),
            Command::UpsertProject(project)
        );
    }

    #[test]
    fn what_the_client_sent_wins_over_the_stored_value() {
        let stored = json!({ "a": { "b": 1, "c": 2 }, "list": [1, 2], "kept": true, "gone": 7 });
        let sent = json!({ "a": { "b": 3 }, "list": [9], "gone": null, "new": "x" });
        assert_eq!(
            merge(stored, sent),
            json!({ "a": { "b": 3, "c": 2 }, "list": [9], "kept": true, "gone": null, "new": "x" })
        );
    }
}
