use mh_protocol::AgentId;
use mh_protocol::agents::{Agent, Status};
use rune::{Align, El, HasPopup, Side, Tx, row, text};

use super::{actions, texts, tree};
use crate::app::AppState;
use crate::theme::Tokens;
use crate::ui::{
    Button, ButtonKind, ButtonSize, MENU_GAP, MenuItem, POPOVER_GAP, POPOVERS, attach,
    body_2_regular, body_medium, dismissable, icon_button, icons, menu, popover,
};

pub const MENU_KEY: &str = "drawer-options";
pub const ACTION_KEY: &str = "drawer-options-action";
pub const CANCEL_KEY: &str = "agent-remove-cancel";
pub const CONFIRM_KEY: &str = "agent-remove-confirm";

pub struct Acting {
    pub agent: AgentId,
    pub removes: bool,
}

pub fn button(t: &Tokens, s: &AppState, agent: &Agent) -> Option<El> {
    if agent.parent.is_some() {
        return None;
    }
    let works = matches!(agent.status, Status::Planning | Status::Running);
    let acting = s.panel.acting.as_ref().filter(|x| x.agent == agent.id);
    let is_open = acting.is_some();
    let id = agent.id.clone();
    let label = texts::options_of(t.lang, &agent.name);
    let button = icon_button(t, MENU_KEY, label, &icons::MORE, 16.0, 24.0)
        .has_popup(HasPopup::Menu)
        .expanded(is_open)
        .on_press(move |s: &mut AppState, tx: &mut Tx| {
            if is_open {
                actions::close_options(s, tx);
            } else {
                actions::open_options(s, id.clone(), tx);
            }
        });
    let Some(acting) = acting else {
        return Some(button);
    };
    let (surface, gap) = if acting.removes && !works {
        (confirmation(t, s, agent), POPOVER_GAP)
    } else {
        (choices(t, agent, works), MENU_GAP)
    };
    let surface = dismissable(surface, MENU_KEY, actions::close_options);
    let surface = attach(surface, MENU_KEY, Side::Bottom, Align::End, gap);
    Some(button.portal(POPOVERS, surface))
}

fn choices(t: &Tokens, agent: &Agent, works: bool) -> El {
    let id = agent.id.clone();
    let label = if works { texts::STOP } else { texts::REMOVE };
    let choice = MenuItem::new(ACTION_KEY, label.get(t.lang))
        .build(t)
        .role("menuitem")
        .on_press(move |s: &mut AppState, tx: &mut Tx| {
            if works {
                actions::stop(s, id.clone(), tx);
            } else {
                actions::ask_to_remove(s, id.clone(), tx);
            }
        });
    menu(t, "agent-options", texts::options_of(t.lang, &agent.name)).child(choice)
}

fn confirmation(t: &Tokens, s: &AppState, agent: &Agent) -> El {
    let title = texts::removes(t.lang, &agent.name);
    let subagents = tree::descendants(&s.client.state().agents, &agent.id).len();
    let about = |about: String| {
        text(about)
            .font(body_2_regular())
            .color(t.board.text_secondary)
            .wrap()
    };
    let (id, name) = (agent.id.clone(), agent.name.clone());
    let cancel = Button::new(CANCEL_KEY, texts::CANCEL.get(t.lang))
        .kind(ButtonKind::Secondary)
        .size(ButtonSize::Small)
        .build(t)
        .on_press(actions::close_options);
    let remove = Button::new(CONFIRM_KEY, texts::REMOVE.get(t.lang))
        .kind(ButtonKind::Danger)
        .size(ButtonSize::Small)
        .build(t)
        .on_press(move |s: &mut AppState, tx: &mut Tx| actions::remove(s, id.clone(), &name, tx));
    popover(t, "agent-removes", title.clone())
        .role("alertdialog")
        .w(320.0)
        .child(
            text(title)
                .font(body_medium())
                .color(t.board.text_primary)
                .wrap(),
        )
        .child(about(texts::REMOVE_ABOUT.get(t.lang).into()))
        .children((subagents > 0).then(|| about(texts::also_removes(t.lang, subagents))))
        .child(row().gap(8.0).justify_end().child(cancel).child(remove))
}
