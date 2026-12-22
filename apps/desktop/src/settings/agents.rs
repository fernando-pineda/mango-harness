use mh_protocol::settings::{AgentProfile, Avatar, Command};
use rune::{Color, Cursor, Cx, El, TextEdit, Tx, col, el, row, text};

use super::parts::{
    code, field, head, help, line, named_by_id, page, primary, secondary, section, select,
    two_columns,
};
use super::texts;
use crate::app::AppState;
use crate::avatar::{self, Eyes, FoldShape, SWATCHES, hex_to_color, resolve_hex};
use crate::theme::Tokens;
use crate::ui::{
    Button, ButtonKind, ButtonSize, ContextEntry, body_2_regular, body_medium, context_menu,
    effort_label, effort_levels, icons, provider_icon, provider_label, text_area, text_field,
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
    let provider = settings.chief.provider.clone();
    let model = settings
        .providers
        .iter()
        .find(|p| p.id == provider)
        .map(|p| p.default_model.clone())
        .unwrap_or_default();
    let effort = settings.chief.effort.clone();
    s.settings.agent_editor.open_new(&provider, &model, &effort);
}

pub fn close_form(s: &mut AppState) -> bool {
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

        let mut meta_parts = vec![provider_label(&profile.provider).to_owned()];
        if !profile.model.is_empty() {
            meta_parts.push(profile.model.clone());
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
            s.settings.agent_editor.open_edit(&edit_profile);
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
            s.client
                .send(mh_protocol::Command::Settings(Command::RemoveAgent {
                    id: del_id.clone(),
                }));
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
                        "edit" => s.settings.agent_editor.open_edit(&edit_p),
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
                            s.client
                                .send(mh_protocol::Command::Settings(Command::RemoveAgent {
                                    id: rem_id.clone(),
                                }));
                        }
                        _ => {}
                    },
                    tx,
                );
            });
        rows = rows.child(row_el);
    }
    let _ = s;
    col()
        .w_full()
        .gap(8.0)
        .child(
            row()
                .w_full()
                .center_y()
                .justify_between()
                .child(section(t, texts::SAVED_AGENTS.get(t.lang)))
                .child(help(texts::agents_count(t.lang, agents.len()), t)),
        )
        .child(rows)
}

fn editor_view(s: &AppState, cx: &Cx<AppState>, t: &Tokens) -> El {
    let ed = &s.settings.agent_editor;
    let is_edit = ed.existing_id.is_some();
    let title = if is_edit {
        texts::EDIT_AGENT.get(t.lang)
    } else {
        texts::NEW_AGENT.get(t.lang)
    };
    let header = head(t, title, texts::AGENT_FORM_ABOUT.get(t.lang), None);

    let name_input = text_field(
        t,
        "agent-form-name",
        &ed.name,
        texts::NAME.get(t.lang),
        texts::AGENT_NAME_EXAMPLE.get(t.lang),
        false,
        |s: &mut AppState| &mut s.settings.agent_editor.name,
    );

    let providers = s
        .client
        .state()
        .settings
        .providers
        .iter()
        .map(|p| (p.id.clone(), provider_label(&p.id).to_owned()))
        .collect::<Vec<_>>();
    let provider_select = select(
        s,
        cx,
        "agent-form-provider",
        texts::PROVIDER.get(t.lang),
        &ed.provider,
        providers,
        |s, id| {
            s.settings.agent_editor.provider = id.to_owned();
            if let Some(cfg) = s
                .client
                .state()
                .settings
                .providers
                .iter()
                .find(|p| p.id == id)
            {
                s.settings.agent_editor.model = cfg.default_model.clone();
            }
        },
    )
    .build(t);

    let known_models: Vec<String> = s
        .client
        .state()
        .providers
        .providers
        .iter()
        .find(|p| p.id == ed.provider)
        .map(|p| p.models.clone())
        .unwrap_or_default();
    let model_control = if known_models.is_empty() {
        let mut opts = Vec::new();
        if !ed.model.is_empty() {
            opts.push((ed.model.clone(), ed.model.clone()));
        }
        opts.push((String::new(), texts::OWN_MODEL.get(t.lang).to_owned()));
        select(
            s,
            cx,
            "agent-form-model",
            texts::MODEL.get(t.lang),
            &ed.model,
            opts,
            |s, m| s.settings.agent_editor.model = m.to_owned(),
        )
        .build(t)
    } else {
        let mut opts: Vec<(String, String)> = named_by_id(known_models).collect();
        if !ed.model.is_empty() && !opts.iter().any(|(id, _)| id == &ed.model) {
            opts.insert(0, (ed.model.clone(), ed.model.clone()));
        }
        select(
            s,
            cx,
            "agent-form-model",
            texts::MODEL.get(t.lang),
            &ed.model,
            opts,
            |s, m| s.settings.agent_editor.model = m.to_owned(),
        )
        .build(t)
    };

    let reported_efforts = s
        .client
        .state()
        .providers
        .providers
        .iter()
        .find(|p| p.id == ed.provider)
        .map(|p| p.efforts.as_slice())
        .unwrap_or(&[]);
    let efforts: Vec<(String, String)> = effort_levels(reported_efforts)
        .into_iter()
        .map(|lvl| {
            let label = effort_label(t.lang, &lvl);
            (lvl, label)
        })
        .collect();
    let effort_select = select(
        s,
        cx,
        "agent-form-effort",
        texts::EFFORT.get(t.lang),
        &ed.effort,
        efforts,
        |s, e| s.settings.agent_editor.effort = e.to_owned(),
    )
    .build(t);

    let avatar_bar = avatar_picker_strip(t, &ed.avatar);

    let instructions_area = text_area(
        t,
        "agent-form-instructions",
        &ed.instructions,
        texts::AGENT_INSTRUCTIONS.get(t.lang),
        code(),
        210.0,
        |s: &mut AppState| &mut s.settings.agent_editor.instructions,
    )
    .border_layout();

    let actions = row()
        .w_full()
        .justify_between()
        .center_y()
        .child(help(texts::AGENT_INSTRUCTIONS_ABOUT.get(t.lang), t))
        .child(
            row()
                .shrink()
                .gap(8.0)
                .child(
                    secondary(t, "agent-form-cancel", texts::CANCEL.get(t.lang)).on_press(
                        |s: &mut AppState| {
                            s.settings.agent_editor.close();
                        },
                    ),
                )
                .child(
                    primary(t, "agent-form-save", texts::SAVE_AGENT.get(t.lang))
                        .on_press(|s: &mut AppState, tx: &mut Tx| save_agent(s, tx)),
                ),
        );

    let body = col()
        .w_full()
        .gap(14.0)
        .child(avatar_bar)
        .child(two_columns(
            field(t, texts::NAME.get(t.lang), name_input),
            field(t, texts::PROVIDER.get(t.lang), provider_select),
            260.0,
            14.0,
        ))
        .child(two_columns(
            field(t, texts::MODEL.get(t.lang), model_control),
            field(t, texts::EFFORT.get(t.lang), effort_select),
            260.0,
            14.0,
        ))
        .child(field(
            t,
            texts::AGENT_INSTRUCTIONS.get(t.lang),
            instructions_area,
        ))
        .child(actions);

    page("settings-agent-editor", header, body)
}

fn avatar_picker_strip(t: &Tokens, current: &Avatar) -> El {
    let b = t.board;
    let hex = resolve_hex(&current.color);

    let mut shapes = row().gap(6.0).center_y();
    for shape in FoldShape::ALL {
        let active = FoldShape::from_id(&current.shape) == shape;
        let id = shape.id().to_owned();
        shapes = shapes.child(
            el().key(format!("agent-shape-{id}"))
                .role("radio")
                .checked(active)
                .size(34.0, 34.0)
                .radius(8.0)
                .center()
                .cursor(Cursor::Pointer)
                .fill(if active {
                    t.selected
                } else {
                    Color::TRANSPARENT
                })
                .hover_fill(b.background_primary_hover)
                .child(avatar::silhouette(shape, &hex, 24.0))
                .on_press(move |s: &mut AppState| {
                    s.settings.agent_editor.avatar.shape = id.clone();
                }),
        );
    }

    let mut exprs = row().gap(4.0).center_y();
    for eyes in Eyes::ALL.iter().take(7) {
        let active = Eyes::from_id(&current.expression) == *eyes;
        let id = eyes.id().to_owned();
        exprs = exprs.child(
            el().key(format!("agent-expr-{id}"))
                .role("radio")
                .checked(active)
                .size(28.0, 28.0)
                .radius(7.0)
                .center()
                .cursor(Cursor::Pointer)
                .fill(if active {
                    t.selected
                } else {
                    Color::TRANSPARENT
                })
                .hover_fill(b.background_primary_hover)
                .child(avatar::chip_face(*eyes, &hex, 22.0))
                .on_press(move |s: &mut AppState| {
                    s.settings.agent_editor.avatar.expression = id.clone();
                }),
        );
    }

    let mut swatches = row().gap(6.0).center_y();
    for sw in SWATCHES {
        let active = hex.eq_ignore_ascii_case(sw.hex);
        let sw_id = sw.id.to_owned();
        swatches = swatches.child(
            el().key(format!("agent-color-{sw_id}"))
                .role("radio")
                .checked(active)
                .size(20.0, 20.0)
                .radius(10.0)
                .fill(hex_to_color(sw.hex))
                .border(if active { 2.0 } else { 0.0 }, b.text_primary)
                .cursor(Cursor::Pointer)
                .on_press(move |s: &mut AppState| {
                    s.settings.agent_editor.avatar.color = sw_id.clone();
                }),
        );
    }

    row()
        .w_full()
        .center_y()
        .gap(16.0)
        .child(avatar::chief(current, 56.0))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(8.0)
                .child(row().gap(14.0).center_y().child(shapes).child(exprs))
                .child(swatches),
        )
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
