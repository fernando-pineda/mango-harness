use std::collections::HashSet;

use mh_protocol::agents::{Command as AgentsCommand, Group};
use mh_protocol::{Command as Workspace, GroupId, ProjectId};
use rune::{Color, Cursor, Cx, El, ScrollSpec, TextEdit, Tx, col, el, icon, row, text};

use super::texts;
use crate::app::AppState;
use crate::avatar;
use crate::theme::Tokens;
use crate::ui::{
    Button, ButtonKind, ButtonSize, CloseSize, Select, body_2_regular, body_medium, body_regular,
    close_button, icons, modal, modal_backdrop, modal_header, modal_title, provider_label,
    text_area, text_field,
};

#[derive(Default)]
pub struct GroupModal {
    pub open: bool,
    pub editing_id: Option<GroupId>,
    pub name: TextEdit,
    pub rules: TextEdit,
    pub project: Option<ProjectId>,
    pub project_open: bool,
    pub members: HashSet<String>,
    pub chief: Option<String>,
}

impl GroupModal {
    pub fn open_new(&mut self, initial_member: Option<String>, default_project: Option<ProjectId>) {
        self.open = true;
        self.editing_id = None;
        self.name = TextEdit::default();
        self.rules = TextEdit::default();
        self.project = default_project;
        self.project_open = false;
        self.members.clear();
        if let Some(m) = &initial_member {
            self.members.insert(m.clone());
        }
        self.chief = initial_member;
    }

    pub fn open_edit(&mut self, group: &Group) {
        self.open = true;
        self.editing_id = Some(group.id.clone());
        self.name = TextEdit::new(group.name.clone());
        self.rules = TextEdit::new(group.rules.clone());
        self.project = group.project.clone();
        self.project_open = false;
        self.members = group.members.iter().cloned().collect();
        self.chief = group.chief.clone();
    }

    pub fn close(&mut self) -> bool {
        let was = self.open;
        self.open = false;
        self.editing_id = None;
        self.rules = TextEdit::default();
        self.project = None;
        self.project_open = false;
        self.chief = None;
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
    let project_control = if state.settings.projects.is_empty() {
        text(texts::NO_GROUP_PROJECTS.get(t.lang))
            .font(body_2_regular())
            .color(b.text_tertiary)
    } else {
        let options: Vec<(String, String)> = state
            .settings
            .projects
            .iter()
            .map(|p| (p.id.clone(), format!("#{}", p.id)))
            .collect();
        let current = gm
            .project
            .clone()
            .unwrap_or_else(|| texts::SELECT_GROUP_PROJECT.get(t.lang).to_owned());
        Select::new(
            "group-modal-project",
            texts::GROUP_PROJECT.get(t.lang),
            current,
            options,
            |s: &mut AppState, _| {
                s.panel.group_modal.project_open = !s.panel.group_modal.project_open;
            },
            |s: &mut AppState, chosen, _| {
                s.panel.group_modal.project = Some(chosen.to_owned());
                s.panel.group_modal.project_open = false;
            },
        )
        .open(gm.project_open)
        .menu_width(240.0)
        .leading_icon(|_, t| {
            icon(&icons::FOLDER, 14.0)
                .color(t.board.foreground_icon_secondary)
                .a11y_hidden()
        })
        .build(t)
    };

    let rules_input = text_area(
        t,
        "group-modal-rules",
        &gm.rules,
        texts::GROUP_RULES.get(t.lang),
        body_regular(),
        84.0,
        |s: &mut AppState| &mut s.panel.group_modal.rules,
    )
    .border_layout();

    let mut member_list = col()
        .grow(1.0)
        .min_h(0.0)
        .w_full()
        .gap(4.0)
        .scroll(ScrollSpec::default());

    let mut seen = HashSet::new();
    let mut candidates = Vec::new();
    for profile in &state.settings.agents {
        if seen.insert(profile.id.clone()) {
            candidates.push((
                profile.id.clone(),
                profile.name.clone(),
                provider_label(&profile.provider),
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
        let mut selected = Vec::new();
        let mut rest = Vec::new();
        for candidate in candidates {
            if gm.members.contains(&candidate.0) {
                selected.push(candidate);
            } else {
                rest.push(candidate);
            }
        }
        if let Some(chief) = &gm.chief
            && let Some(at) = selected.iter().position(|(cid, ..)| cid == chief)
        {
            let first = selected.remove(at);
            selected.insert(0, first);
        }
        for (cid, cname, sub, av) in selected.into_iter().chain(rest) {
            let checked = gm.members.contains(&cid);
            let toggle_id = cid.clone();
            let chief_id = cid.clone();
            let chief_name = cname.clone();
            let is_chief = gm.chief.as_deref() == Some(cid.as_str());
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
                    .children(checked.then(|| {
                        el().key(format!("group-chief-{cid}"))
                            .role("radio")
                            .checked(is_chief)
                            .label(texts::group_chief_for(t.lang, &chief_name))
                            .help(texts::group_chief_for(t.lang, &chief_name))
                            .size(28.0, 28.0)
                            .center()
                            .radius(8.0)
                            .cursor(Cursor::Pointer)
                            .fill(if is_chief {
                                b.status_dot_yellow.alpha(0.16)
                            } else {
                                Color::TRANSPARENT
                            })
                            .hover_fill(b.background_primary_hover)
                            .focusable(true)
                            .press_on_space_release()
                            .focus_ring(2.0, 0.0, b.border_focus_ring)
                            .child(
                                icon(
                                    if is_chief {
                                        &icons::CROWN_FILL
                                    } else {
                                        &icons::CROWN
                                    },
                                    16.0,
                                )
                                .color(if is_chief {
                                    b.status_dot_yellow
                                } else {
                                    b.foreground_icon_tertiary
                                })
                                .a11y_hidden(),
                            )
                            .on_press(move |s: &mut AppState| {
                                s.panel.group_modal.chief = Some(chief_id.clone());
                            })
                    }))
                    .children(
                        checked
                            .then(|| icon(&icons::CHECK, 15.0).color(b.accent_500).a11y_hidden()),
                    )
                    .on_press(move |s: &mut AppState| {
                        if !s.panel.group_modal.members.remove(&toggle_id) {
                            s.panel.group_modal.members.insert(toggle_id.clone());
                        } else if s.panel.group_modal.chief.as_deref() == Some(toggle_id.as_str()) {
                            s.panel.group_modal.chief = None;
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
                    let members: Vec<String> =
                        s.panel.group_modal.members.iter().cloned().collect();
                    let chief = s
                        .panel
                        .group_modal
                        .chief
                        .clone()
                        .filter(|chief| members.contains(chief));
                    if chief.is_none() {
                        s.notify(texts::NEEDS_GROUP_CHIEF.get(s.lang()), tx);
                        return;
                    }
                    let id = s.panel.group_modal.editing_id.clone();
                    let rules = s.panel.group_modal.rules.text.trim().to_owned();
                    let project = s
                        .panel
                        .group_modal
                        .project
                        .clone()
                        .filter(|p| !p.trim().is_empty());
                    s.panel.group_modal.close();
                    s.client.send(Workspace::Agents(AgentsCommand::UpsertGroup {
                        id,
                        name,
                        members,
                        chief,
                        rules: Some(rules),
                        project,
                        is_bot_group: false,
                        notifications: None,
                    }));
                }),
        );

    let dialog = modal(t, "group-modal", title)
        .size(
            (win_w * 0.52).clamp(400.0, 520.0),
            (win_h * 0.76).clamp(480.0, 660.0),
        )
        .modal_tx(true, |s: &mut AppState, _| {
            s.panel.group_modal.close();
        })
        .modal_scope(crate::app::BELOW_TOPBAR)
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
                        col()
                            .gap(6.0)
                            .child(
                                text(texts::GROUP_PROJECT.get(t.lang))
                                    .font(body_regular())
                                    .color(b.text_secondary),
                            )
                            .child(project_control),
                    )
                    .child(
                        col()
                            .gap(6.0)
                            .child(
                                text(texts::GROUP_RULES.get(t.lang))
                                    .font(body_regular())
                                    .color(b.text_secondary),
                            )
                            .child(rules_input)
                            .child(
                                text(texts::GROUP_RULES_ABOUT.get(t.lang))
                                    .font(body_2_regular())
                                    .color(b.text_tertiary),
                            ),
                    )
                    .child(
                        text(texts::GROUP_MEMBERS.get(t.lang))
                            .font(body_regular())
                            .color(b.text_secondary),
                    )
                    .child(member_list)
                    .child(
                        text(if gm.chief.is_some() {
                            texts::GROUP_CHIEF_HINT.get(t.lang)
                        } else {
                            texts::NEEDS_GROUP_CHIEF.get(t.lang)
                        })
                        .font(body_2_regular())
                        .color(if gm.chief.is_some() {
                            b.text_secondary
                        } else {
                            b.status_dot_yellow
                        }),
                    )
                    .child(footer),
            ),
        );

    Some(
        el().key("group-modal-layer")
            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .center()
            .child(modal_backdrop("group-modal-scrim"))
            .child(dialog),
    )
}
