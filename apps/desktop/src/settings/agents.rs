use std::rc::Rc;

use mh_protocol::settings::{AgentProfile, Avatar, Command};
use rune::{Align, Cx, El, Side, TextEdit, Tx, col, row, text};

use super::chief::{self, AvatarTarget};
use super::parts::{field, head, help, line, page, primary, secondary, two_columns};
use super::texts;
use crate::app::AppState;
use crate::avatar;
use crate::theme::Tokens;
use crate::ui::provider_picker::{self, PickerLabels, PickerSpec, TriggerStyle};
use crate::ui::{
    self, Button, ButtonKind, ButtonSize, ContextEntry, body_2_regular, body_medium, body_regular,
    context_menu, effort_label, icons, provider_icon, provider_label, text_area, text_field,
};

#[derive(Default)]
pub struct AgentEditor {
    pub editing: bool,
    pub existing_id: Option<String>,
    pub name: TextEdit,
    pub provider: String,
    pub model: String,
    pub effort: String,
    pub instructions: TextEdit,
    pub avatar: Avatar,
}

impl AgentEditor {
    pub fn open_new(&mut self, default_provider: &str, default_model: &str, default_effort: &str) {
        self.editing = true;
        self.existing_id = None;
        self.name = TextEdit::default();
        self.provider = if default_provider.is_empty() {
            "anthropic".into()
        } else {
            default_provider.into()
        };
        self.model = default_model.into();
        self.effort = if default_effort.is_empty() {
            "high".into()
        } else {
            default_effort.into()
        };
        self.instructions = TextEdit::default();
        self.avatar = Avatar {
            expression: "neutral".into(),
            shape: "bean".into(),
            color: "menta".into(),
        };
    }

    pub fn open_edit(&mut self, profile: &AgentProfile) {
        self.editing = true;
        self.existing_id = Some(profile.id.clone());
        self.name = TextEdit::new(profile.name.clone());
        self.provider = profile.provider.clone();
        self.model = profile.model.clone();
        self.effort = profile.effort.clone();
        self.instructions = TextEdit::new(profile.instructions.clone());
        self.avatar = if profile.avatar.shape.is_empty() {
            Avatar {
                expression: "neutral".into(),
                shape: "bean".into(),
                color: "menta".into(),
            }
        } else {
            profile.avatar.clone()
        };
    }

    pub fn close(&mut self) -> bool {
        let was = self.editing;
        self.editing = false;
        self.existing_id = None;
        was
    }
}

pub fn open_new_agent(s: &mut AppState) {
    let settings = &s.client.state().settings;
    let provider = ui::canonical_provider_id(&settings.chief.provider).to_owned();
    let model = settings
        .providers
        .iter()
        .find(|p| ui::canonical_provider_id(&p.id) == provider)
        .map(|p| p.default_model.clone())
        .unwrap_or_default();
    let effort = settings.chief.effort.clone();
    s.settings.agent_editor.open_new(&provider, &model, &effort);
    let avatar = s.settings.agent_editor.avatar.clone();
    chief::sync_avatar_state(s, &avatar);
}

fn open_edit_agent(s: &mut AppState, profile: &AgentProfile) {
    s.settings.agent_editor.open_edit(profile);
    let avatar = s.settings.agent_editor.avatar.clone();
    chief::sync_avatar_state(s, &avatar);
}

pub fn close_form(s: &mut AppState) -> bool {
    s.settings.open_popover = None;
    s.settings.model_query = TextEdit::default();
    s.settings.avatar_anim.color_open = false;
    s.settings.agent_editor.close()
}

pub fn view(s: &AppState, cx: &Cx<AppState>, t: &Tokens) -> El {
    if s.settings.agent_editor.editing {
        return editor_view(s, cx, t);
    }
    let agents = &s.client.state().settings.agents;
    let add = primary(t, "settings-agent-add", texts::ADD_AGENT.get(t.lang))
        .on_press(|s: &mut AppState| open_new_agent(s));
    let header = head(
        t,
        texts::AGENTS.get(t.lang),
        texts::AGENTS_ABOUT.get(t.lang),
        Some(add),
    );
    let body = if agents.is_empty() {
        empty_view(t)
    } else {
        list_view(s, t, agents)
    };
    page("settings-agents", header, body)
}

fn empty_view(t: &Tokens) -> El {
    col()
        .w_full()
        .py(48.0)
        .gap(12.0)
        .items_center()
        .child(line(
            texts::NO_SAVED_AGENTS.get(t.lang),
            body_medium(),
            t.board.text_primary,
        ))
        .child(help(texts::NO_SAVED_AGENTS_ABOUT.get(t.lang), t))
        .child(
            primary(t, "settings-agent-add-empty", texts::ADD_AGENT.get(t.lang))
                .on_press(|s: &mut AppState| open_new_agent(s)),
        )
}

fn list_view(s: &AppState, t: &Tokens, agents: &[AgentProfile]) -> El {
    let b = t.board;
    let mut rows = col().w_full();
    for (idx, profile) in agents.iter().enumerate() {
        let top = if idx > 0 { 1.0 } else { 0.0 };
        let edit_profile = profile.clone();
        let dup_profile = profile.clone();
        let del_id = profile.id.clone();
        let del_id_ctx = profile.id.clone();
        let edit_profile_ctx = profile.clone();
        let lang = t.lang;

        let provider_info = s.client.state().providers.providers.iter().find(|p| {
            ui::canonical_provider_id(&p.id) == ui::canonical_provider_id(&profile.provider)
        });
        let mut meta_parts = vec![provider_label(&profile.provider)];
        if !profile.model.is_empty() {
            meta_parts.push(ui::model_display_name(provider_info, &profile.model));
        }
        if !profile.effort.is_empty() {
            meta_parts.push(effort_label(t.lang, &profile.effort));
        }
        let meta = meta_parts.join(" · ");

        let edit_btn = Button::new(
            format!("agent-edit-{}", profile.id),
            texts::EDIT.get(t.lang),
        )
        .kind(ButtonKind::Ghost)
        .size(ButtonSize::Xs)
        .leading_icon(&icons::EDIT)
        .build(t)
        .on_press(move |s: &mut AppState| {
            open_edit_agent(s, &edit_profile);
        });

        let del_btn = Button::new(
            format!("agent-delete-{}", profile.id),
            texts::DELETE.get(t.lang),
        )
        .kind(ButtonKind::Ghost)
        .size(ButtonSize::Xs)
        .leading_icon(&icons::DELETE)
        .build(t)
        .on_press(move |s: &mut AppState| {
            s.settings.deleting_agent = false;
            s.settings.confirm_delete_agent = Some(del_id.clone());
        });

        let row_el = row()
            .key(format!("saved-agent-{}", profile.id))
            .w_full()
            .py(14.0)
            .gap(14.0)
            .items_start()
            .border_sides([top, 0.0, 0.0, 0.0], b.separator_border)
            .border_layout()
            .child(avatar::chief(&profile.avatar, 36.0))
            .child(
                col()
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(4.0)
                    .child(
                        row()
                            .center_y()
                            .gap(8.0)
                            .child(line(&profile.name, body_medium(), b.text_primary))
                            .child(provider_icon(t, &profile.provider, 13.0))
                            .child(line(meta, body_2_regular(), b.text_secondary).truncate()),
                    )
                    .children((!profile.instructions.trim().is_empty()).then(|| {
                        text(profile.instructions.clone())
                            .font(body_2_regular())
                            .color(b.text_secondary)
                            .wrap()
                            .max_lines(2)
                    })),
            )
            .child(
                row()
                    .shrink()
                    .center_y()
                    .gap(4.0)
                    .child(edit_btn)
                    .child(del_btn),
            )
            .on_secondary_press(move |s: &mut AppState, press, tx| {
                let edit_p = edit_profile_ctx.clone();
                let dup_p = dup_profile.clone();
                let rem_id = del_id_ctx.clone();
                let entries = vec![
                    ContextEntry::item("edit", texts::EDIT.get(lang))
                        .icon(&icons::EDIT)
                        .symbol("pencil"),
                    ContextEntry::item("duplicate", texts::DUPLICATE.get(lang))
                        .icon(&icons::COPY)
                        .symbol("plus.square.on.square"),
                    ContextEntry::Separator,
                    ContextEntry::item("delete", texts::DELETE.get(lang))
                        .icon(&icons::DELETE)
                        .symbol("trash")
                        .destructive(),
                ];
                context_menu::open(
                    s,
                    press,
                    entries,
                    move |s, picked, _| match picked {
                        "edit" => open_edit_agent(s, &edit_p),
                        "duplicate" => {
                            let mut copy = dup_p.clone();
                            copy.id = free_agent_id(
                                &s.client.state().settings.agents,
                                &format!("{}-copy", copy.name),
                            );
                            copy.name = format!("{} copy", copy.name);
                            s.client
                                .send(mh_protocol::Command::Settings(Command::UpsertAgent(copy)));
                        }
                        "delete" => {
                            s.settings.deleting_agent = false;
                            s.settings.confirm_delete_agent = Some(rem_id.clone());
                        }
                        _ => {}
                    },
                    tx,
                );
            });
        rows = rows.child(row_el);
    }
    let _ = s;
    rows
}

pub(super) fn delete_dialog(s: &AppState, t: &Tokens) -> Option<El> {
    let target_id = s.settings.confirm_delete_agent.as_ref()?;
    let target_name = s
        .client
        .state()
        .settings
        .agents
        .iter()
        .find(|a| a.id == *target_id)
        .map(|a| a.name.as_str())
        .unwrap_or(target_id.as_str());
    let pending = s.settings.deleting_agent;
    let confirm_id = target_id.clone();
    let confirm_label = if pending {
        texts::DELETE_AGENT_PENDING.get(t.lang)
    } else {
        texts::DELETE_AGENT_CONFIRM.get(t.lang)
    };
    let card = ui::modal(
        t,
        "agent-delete-dialog",
        texts::DELETE_AGENT_TITLE.get(t.lang),
    )
    .w(420.0)
    .padding(20.0)
    .gap(16.0)
    .modal_tx(true, |s: &mut AppState, _| {
        s.settings.confirm_delete_agent = None;
        s.settings.deleting_agent = false;
    })
    .modal_scope(crate::app::BELOW_TOPBAR)
    .on_escape(|s: &mut AppState, _| {
        s.settings.confirm_delete_agent = None;
        s.settings.deleting_agent = false;
    })
    .child(
        col()
            .w_full()
            .gap(16.0)
            .child(
                col()
                    .w_full()
                    .gap(8.0)
                    .child(line(
                        texts::DELETE_AGENT_TITLE.get(t.lang),
                        ui::title_3_medium(),
                        t.board.text_primary,
                    ))
                    .child(help(
                        texts::delete_agent_description(t.lang, target_name),
                        t,
                    )),
            )
            .child(
                row()
                    .w_full()
                    .justify_end()
                    .gap(8.0)
                    .child(
                        secondary(t, "agent-delete-cancel", texts::CANCEL.get(t.lang))
                            .disabled(pending)
                            .on_press(|s: &mut AppState| {
                                s.settings.confirm_delete_agent = None;
                                s.settings.deleting_agent = false;
                            }),
                    )
                    .child(
                        Button::new("agent-delete-confirm", confirm_label)
                            .kind(ButtonKind::Danger)
                            .size(ButtonSize::Small)
                            .disabled(pending)
                            .build(t)
                            .on_press(move |s: &mut AppState| {
                                s.settings.deleting_agent = true;
                                s.client.send(mh_protocol::Command::Settings(
                                    Command::RemoveAgent {
                                        id: confirm_id.clone(),
                                    },
                                ));
                                s.settings.confirm_delete_agent = None;
                                s.settings.deleting_agent = false;
                            }),
                    ),
            ),
    );
    Some(
        rune::el()
            .key("agent-delete-layer")
            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .center()
            .child(crate::ui::modal_backdrop("agent-delete-scrim"))
            .child(card),
    )
}

fn editor_view(s: &AppState, _cx: &Cx<AppState>, t: &Tokens) -> El {
    let ed = &s.settings.agent_editor;
    let is_edit = ed.existing_id.is_some();
    let title = if is_edit {
        texts::EDIT_AGENT.get(t.lang)
    } else {
        texts::NEW_AGENT.get(t.lang)
    };
    let save_btn = primary(t, "agent-form-save", texts::SAVE_AGENT.get(t.lang))
        .on_press(|s: &mut AppState, tx: &mut Tx| save_agent(s, tx));
    let header = head(
        t,
        title,
        texts::AGENT_FORM_ABOUT.get(t.lang),
        Some(save_btn),
    );

    let display_name = {
        let trimmed = ed.name.text.trim();
        if trimmed.is_empty() {
            texts::AGENT_NAME_EXAMPLE.get(t.lang).to_owned()
        } else {
            trimmed.to_owned()
        }
    };
    let picker = chief::avatar_creator(
        s,
        t,
        AvatarTarget::Agent,
        &ed.avatar,
        display_name,
        &ed.provider,
        &ed.model,
        &ed.effort,
    );

    let name_input = text_field(
        t,
        "agent-form-name",
        &ed.name,
        texts::NAME.get(t.lang),
        texts::AGENT_NAME_EXAMPLE.get(t.lang),
        false,
        |s: &mut AppState| &mut s.settings.agent_editor.name,
    );

    let provider_id = ui::canonical_provider_id(&ed.provider);
    let provider_control = provider_picker::build(PickerSpec {
        state: s.client.state(),
        t,
        labels: PickerLabels {
            trigger_title: texts::PROVIDER_AND_EFFORT.get(t.lang),
            provider: texts::PROVIDER.get(t.lang),
            model: texts::MODEL.get(t.lang),
            own_model: texts::OWN_MODEL.get(t.lang),
            search_models: texts::SEARCH_MODELS.get(t.lang),
            clear_search: texts::CLEAR_SEARCH.get(t.lang),
            no_matching_models: texts::NO_MATCHING_MODELS.get(t.lang),
        },
        trigger_key: "agent-form-provider",
        menu_key: "agent-form-provider-menu",
        search_key: "agent-form-model-search",
        item_prefix: "agent-form",
        style: TriggerStyle::Field,
        side: Side::Bottom,
        align: Align::Start,
        open: s.settings.open_popover.as_deref() == Some("agent-form-provider"),
        provider_id,
        selected_model: &ed.model,
        selected_effort: &ed.effort,
        query: &s.settings.model_query,
        on_toggle: Rc::new(|s: &mut AppState| s.settings.toggle_popover("agent-form-provider")),
        on_close: Rc::new(|s: &mut AppState| {
            if s.settings.open_popover.as_deref() == Some("agent-form-provider") {
                s.settings.open_popover = None;
                s.settings.model_query = TextEdit::default();
            }
        }),
        query_mut: Rc::new(|s: &mut AppState| &mut s.settings.model_query),
        on_clear_query: Rc::new(|s: &mut AppState| s.settings.model_query = TextEdit::default()),
        on_provider: Rc::new(|s: &mut AppState, id: String| {
            s.settings.model_query = TextEdit::default();
            s.settings.agent_editor.provider = id.clone();
            let default_model = s
                .client
                .state()
                .settings
                .providers
                .iter()
                .find(|p| ui::canonical_provider_id(&p.id) == id)
                .map(|p| p.default_model.clone())
                .unwrap_or_default();
            s.settings.agent_editor.model = default_model;
        }),
        on_model: Rc::new(|s: &mut AppState, m: String| {
            s.settings.agent_editor.model = m;
        }),
        on_effort: Rc::new(|s: &mut AppState, e: String| {
            s.settings.agent_editor.effort = e;
        }),
    });

    let instructions_area = text_area(
        t,
        "agent-form-instructions",
        &ed.instructions,
        texts::AGENT_INSTRUCTIONS.get(t.lang),
        body_regular(),
        210.0,
        |s: &mut AppState| &mut s.settings.agent_editor.instructions,
    );

    let footer = row()
        .w_full()
        .gap(12.0)
        .justify_between()
        .items_start()
        .child(
            help(texts::AGENT_INSTRUCTIONS_ABOUT.get(t.lang), t)
                .grow(1.0)
                .min_w(0.0)
                .shrink(),
        )
        .child(
            secondary(t, "agent-form-cancel", texts::CANCEL.get(t.lang))
                .shrink()
                .on_press(|s: &mut AppState| {
                    close_form(s);
                }),
        );

    let form_col = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(14.0)
        .child(two_columns(
            field(t, texts::NAME.get(t.lang), name_input),
            field(t, texts::PROVIDER.get(t.lang), provider_control),
            190.0,
            12.0,
        ))
        .child(field(
            t,
            texts::AGENT_INSTRUCTIONS.get(t.lang),
            instructions_area,
        ))
        .child(footer);

    let body = row()
        .w_full()
        .min_w(0.0)
        .items_start()
        .gap(24.0)
        .child(picker)
        .child(form_col);

    page("settings-agent-editor", header, body)
}

fn save_agent(s: &mut AppState, tx: &mut Tx) {
    let name = s.settings.agent_editor.name.text.trim().to_owned();
    if name.is_empty() {
        return s.notify(texts::NEEDS_NAME.get(s.lang()), tx);
    }
    let id = s
        .settings
        .agent_editor
        .existing_id
        .clone()
        .unwrap_or_else(|| free_agent_id(&s.client.state().settings.agents, &name));
    let profile = AgentProfile {
        id,
        name,
        avatar: s.settings.agent_editor.avatar.clone(),
        provider: s.settings.agent_editor.provider.clone(),
        model: s.settings.agent_editor.model.clone(),
        effort: s.settings.agent_editor.effort.clone(),
        instructions: s.settings.agent_editor.instructions.text.clone(),
        default_project: None,
    };
    s.settings.agent_editor.close();
    s.client
        .send(mh_protocol::Command::Settings(Command::UpsertAgent(
            profile,
        )));
    s.notify(texts::AGENT_SAVED.get(s.lang()), tx);
}

fn free_agent_id(existing: &[AgentProfile], name: &str) -> String {
    let mut slug = String::new();
    for ch in name.chars().flat_map(char::to_lowercase) {
        let ch = match ch {
            'á' => 'a',
            'é' => 'e',
            'í' => 'i',
            'ó' => 'o',
            'ú' | 'ü' => 'u',
            'ñ' => 'n',
            c if c.is_ascii_alphanumeric() => c,
            _ => '-',
        };
        if ch != '-' || !(slug.is_empty() || slug.ends_with('-')) {
            slug.push(ch);
        }
    }
    let base = slug.trim_end_matches('-');
    let base = if base.is_empty() { "agent" } else { base };
    let numbered = (2..).map(|n| format!("{base}-{n}"));
    std::iter::once(base.to_owned())
        .chain(numbered)
        .find(|cand| existing.iter().all(|a| a.id != *cand))
        .unwrap_or_else(|| "agent".to_owned())
}
