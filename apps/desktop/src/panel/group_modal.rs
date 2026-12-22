use std::collections::HashSet;

use mh_protocol::agents::{Command as AgentsCommand, Group};
use mh_protocol::{Command as Workspace, GroupId};
use rune::{Color, Cursor, Cx, El, ScrollSpec, TextEdit, Tx, col, el, icon, row, text};

use super::texts;
use crate::app::AppState;
use crate::avatar;
use crate::theme::Tokens;
use crate::ui::{
    Button, ButtonKind, ButtonSize, CloseSize, POPOVERS, body_2_regular, body_medium, body_regular,
    close_button, icons, modal, modal_backdrop, modal_header, modal_title, text_field,
};

#[derive(Default)]
pub struct GroupModal {
    pub open: bool,
    pub editing_id: Option<GroupId>,
    pub name: TextEdit,
    pub members: HashSet<String>,
}

impl GroupModal {
    pub fn open_new(&mut self, initial_member: Option<String>) {
        self.open = true;
        self.editing_id = None;
        self.name = TextEdit::default();
        self.members.clear();
        if let Some(m) = initial_member {
            self.members.insert(m);
        }
    }

    pub fn open_edit(&mut self, group: &Group) {
        self.open = true;
        self.editing_id = Some(group.id.clone());
        self.name = TextEdit::new(group.name.clone());
        self.members = group.members.iter().cloned().collect();
    }

    pub fn close(&mut self) -> bool {
        let was = self.open;
        self.open = false;
        self.editing_id = None;
        was
    }
}

pub fn view(s: &AppState, cx: &Cx<AppState>, t: &Tokens) -> Option<El> {
    if !s.panel.group_modal.open {
        return None;
    }
    let b = t.board;
    let gm = &s.panel.group_modal;
    let (win_w, win_h) = cx.window_size();
    let title = if gm.editing_id.is_some() {
        texts::EDIT_GROUP.get(t.lang)
    } else {
        texts::NEW_GROUP.get(t.lang)
    };

    let close_btn = close_button(
        t,
        "group-modal-close",
        texts::CANCEL.get(t.lang),
        CloseSize::Sm,
    )
    .on_press(|s: &mut AppState| {
        s.panel.group_modal.close();
    });
    let header = modal_header(modal_title(t, title), [close_btn]);

    let name_input = text_field(
        t,
        "group-modal-name",
        &gm.name,
        texts::GROUP_NAME.get(t.lang),
        texts::GROUP_NAME_EXAMPLE.get(t.lang),
        false,
        |s: &mut AppState| &mut s.panel.group_modal.name,
    );

    let state = s.client.state();
    let mut member_list = col()
        .grow(1.0)
        .min_h(0.0)
        .w_full()
        .gap(4.0)
        .scroll(ScrollSpec::default());

    let mut seen = HashSet::new();
    let mut candidates = Vec::new();
    for agent in state.agents.top_level() {
        if seen.insert(agent.id.clone()) {
            candidates.push((
                agent.id.clone(),
                agent.name.clone(),
                agent.folder.clone(),
                avatar::deployed(agent, &state.settings, 24.0),
            ));
        }
    }
    for profile in &state.settings.agents {
        if seen.insert(profile.id.clone()) {
            candidates.push((
                profile.id.clone(),
                profile.name.clone(),
                profile.provider.clone(),
                avatar::chief(&profile.avatar, 24.0),
            ));
        }
    }

    if candidates.is_empty() {
        member_list = member_list.child(
            el().py(16.0).child(
                text(texts::NO_GROUP_MEMBERS.get(t.lang))
                    .font(body_2_regular())
                    .color(b.text_secondary),
            ),
        );
    } else {
        for (cid, cname, sub, av) in candidates {
            let checked = gm.members.contains(&cid);
            let toggle_id = cid.clone();
            member_list = member_list.child(
                row()
                    .key(format!("group-member-{cid}"))
                    .role("checkbox")
                    .checked(checked)
                    .w_full()
                    .h(38.0)
                    .px(10.0)
                    .gap(10.0)
                    .center_y()
                    .radius(8.0)
                    .cursor(Cursor::Pointer)
                    .fill(if checked {
                        t.selected
                    } else {
                        Color::TRANSPARENT
                    })
                    .hover_fill(b.background_primary_hover)
                    .child(av)
                    .child(
                        text(cname)
                            .font(body_medium())
                            .color(b.text_primary)
                            .grow(1.0)
                            .min_w(0.0)
                            .truncate(),
                    )
                    .child(text(sub).font(body_2_regular()).color(b.text_secondary))
                    .children(
                        checked
                            .then(|| icon(&icons::CHECK, 15.0).color(b.accent_500).a11y_hidden()),
                    )
                    .on_press(move |s: &mut AppState| {
                        if !s.panel.group_modal.members.remove(&toggle_id) {
                            s.panel.group_modal.members.insert(toggle_id.clone());
                        }
                    }),
            );
        }
    }

    let footer = row()
        .w_full()
        .pt(12.0)
        .justify_end()
        .gap(8.0)
        .border_sides([1.0, 0.0, 0.0, 0.0], b.separator_border)
        .border_layout()
        .child(
            Button::new("group-modal-cancel", texts::CANCEL.get(t.lang))
                .kind(ButtonKind::Secondary)
                .size(ButtonSize::Small)
                .build(t)
                .on_press(|s: &mut AppState| {
                    s.panel.group_modal.close();
                }),
        )
        .child(
            Button::new("group-modal-save", texts::SAVE_GROUP.get(t.lang))
                .kind(ButtonKind::Primary)
                .size(ButtonSize::Small)
                .build(t)
                .on_press(|s: &mut AppState, tx: &mut Tx| {
                    let name = s.panel.group_modal.name.text.trim().to_owned();
                    if name.is_empty() {
                        s.notify(texts::NEEDS_GROUP_NAME.get(s.lang()), tx);
                        return;
                    }
                    let id = s.panel.group_modal.editing_id.clone();
                    let members: Vec<String> =
                        s.panel.group_modal.members.iter().cloned().collect();
                    s.panel.group_modal.close();
                    s.client.send(Workspace::Agents(AgentsCommand::UpsertGroup {
                        id,
                        name,
                        members,
                    }));
                }),
        );

    let dialog = modal(t, "group-modal", title)
        .size(
            (win_w * 0.5).clamp(380.0, 480.0),
            (win_h * 0.62).clamp(340.0, 480.0),
        )
        .on_escape(|s: &mut AppState, _| {
            s.panel.group_modal.close();
        })
        .child(
            col().w_full().h_full().child(header).child(
                col()
                    .grow(1.0)
                    .min_h(0.0)
                    .w_full()
                    .px(20.0)
                    .pb(16.0)
                    .gap(12.0)
                    .child(
                        col()
                            .gap(6.0)
                            .child(
                                text(texts::GROUP_NAME.get(t.lang))
                                    .font(body_regular())
                                    .color(b.text_secondary),
                            )
                            .child(name_input),
                    )
                    .child(
                        text(texts::GROUP_MEMBERS.get(t.lang))
                            .font(body_regular())
                            .color(b.text_secondary),
                    )
                    .child(member_list)
                    .child(footer),
            ),
        );

    Some(
        el().key("group-modal-layer")
            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .center()
            .child(
                modal_backdrop("group-modal-scrim").on_press(|s: &mut AppState| {
                    s.panel.group_modal.close();
                }),
            )
            .child(dialog)
            .portal(POPOVERS, el()),
    )
}
