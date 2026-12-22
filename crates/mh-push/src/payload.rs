use mh_i18n::Lang;
use mh_protocol::settings::Chief;
use serde_json::{Value, json};

use crate::texts;
use crate::watch::{Notice, open_gate};

const LONGEST: usize = 240;

pub fn payload(notice: &Notice, chief: &Chief, lang: Lang) -> Value {
    let (title, subtitle, body, thread, open, sender) = match notice {
        Notice::Gate(agent) => {
            let gate = open_gate(agent);
            (
                agent.name.as_str(),
                format!("{} · {}", agent.folder, texts::NEEDS_APPROVAL.get(lang)),
                plain(gate.map_or("", |gate| &gate.title)),
                agent.id.as_str(),
                json!({ "agent": agent.id, "gate": gate.map(|gate| &gate.id) }),
                json!({ "agent": agent.avatar.shape }),
            )
        }
        Notice::Reply(message) => (
            chief.name.as_str(),
            String::new(),
            match &message.error {
                Some(error) => plain(&format!("{}: {error}", texts::FAILED.get(lang))),
                None => plain(&message.text),
            },
            "chat",
            json!({ "message": message.id }),
            json!({ "chief": chief.avatar }),
        ),
    };
    json!({
        "aps": {
            "alert": { "title": title, "subtitle": subtitle, "body": body },
            "sound": "default",
            "mutable-content": 1,
            "thread-id": thread,
        },
        "open": open,
        "sender": sender,
    })
}

fn plain(text: &str) -> String {
    let words: Vec<&str> = text.split_whitespace().collect();
    let line = words.join(" ").replace(['*', '`'], "");
    if line.chars().count() <= LONGEST {
        return line;
    }
    let cut: String = line.chars().take(LONGEST).collect();
    format!("{}…", cut.trim_end())
}

#[cfg(test)]
mod tests {
    use mh_protocol::chat::Role;

    use super::*;

    #[test]
    fn a_gate_opens_its_agent_and_a_reply_the_chat() {
        let state = mh_fixtures::demo();
        let agents = state.agents.agents.iter();
        let nori = agents.clone().find(|a| open_gate(a).is_some()).unwrap();
        let notice = Notice::Gate(Box::new(nori.clone()));
        let gate = payload(&notice, &state.settings.chief, Lang::En);
        assert_eq!(gate["aps"]["alert"]["title"], nori.name);
        assert_eq!(gate["open"]["agent"], nori.id);
        assert_eq!(gate["open"]["gate"], open_gate(nori).unwrap().id);

        let replies = state.chat.messages.iter();
        let said = replies.clone().find(|m| m.role == Role::Chief).unwrap();
        let reply = payload(
            &Notice::Reply(said.clone()),
            &state.settings.chief,
            Lang::En,
        );
        assert_eq!(reply["aps"]["alert"]["title"], state.settings.chief.name);
        assert_eq!(reply["open"]["message"], said.id);
    }

    #[test]
    fn a_notification_speaks_the_language_of_the_owner() {
        let state = mh_fixtures::demo();
        let agents = state.agents.agents.iter();
        let nori = agents.clone().find(|a| open_gate(a).is_some()).unwrap();
        let mut failed = state.chat.messages[0].clone();
        failed.error = Some("quota".into());
        let told = |lang| {
            let alert =
                |notice| payload(&notice, &state.settings.chief, lang)["aps"]["alert"].clone();
            let gate = alert(Notice::Gate(Box::new(nori.clone())));
            let reply = alert(Notice::Reply(failed.clone()));
            [gate["subtitle"].clone(), reply["body"].clone()]
        };
        let folder = &nori.folder;
        let english = [
            format!("{folder} · needs your approval"),
            "Could not reply: quota".into(),
        ];
        let spanish = [
            format!("{folder} · pide tu aprobación"),
            "No pudo responder: quota".into(),
        ];
        assert_eq!(told(Lang::En), english);
        assert_eq!(told(Lang::Es), spanish);
    }

    #[test]
    fn long_text_is_cut_on_a_character_and_loses_its_marks() {
        assert_eq!(
            plain("**Listo**,\n\n`kinal-web`  va"),
            "Listo, kinal-web va"
        );
        let long = plain(&"ñ".repeat(4_000));
        assert_eq!(long.chars().count(), LONGEST + 1);
        assert!(long.ends_with('…'));
    }
}
