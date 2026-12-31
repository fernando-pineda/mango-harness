use std::rc::Rc;

use mh_protocol::Command as Workspace;
use mh_protocol::agents::{
    Agent, BotInput, Command as AgentCommand, RunStatus, SchedulePreset, ScheduledTask,
    ScheduledTaskInput, TaskTarget,
};
use rune::{
    Align, Color, Cursor, Cx, El, ScrollSpec, Side, TextEdit, Tx, col, el, icon, row, text,
};

use super::panel::group_avatar_stack;
use super::{OverviewFilter, texts};
use crate::app::AppState;
use crate::avatar;
use crate::panel::texts as panel_texts;
use crate::settings::avatar_creator::{self, AvatarTarget};
use crate::theme::Tokens;
use crate::ui::provider_picker::{self, PickerLabels, PickerSpec, TriggerStyle};
use crate::ui::{
    self, Button, ButtonKind, ButtonSize, CloseSize, DateCalendar, FieldSize, Select, body_medium,
    body_regular, close_button, icons, modal, modal_backdrop, sans, search_field, shift_month,
    switch, text_area, text_field,
};

pub fn overlays(s: &AppState, cx: &mut Cx<AppState>, t: &Tokens) -> El {
    el().key("bots-modals-layer")
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .children(super::workspace::modal_overlay(s, cx, t))
        .children(tasks_overview_modal(s, cx, t))
        .children(task_history_modal(s, cx, t))
        .children(task_editor_modal(s, cx, t))
        .children(group_edit_modal(s, cx, t))
        .children(bot_edit_modal(s, cx, t))
        .children(leave_group_confirm_modal(s, cx, t))
        .children(delete_bot_confirm_modal(s, cx, t))
}

fn field_col(t: &Tokens, label: &str, opt: Option<&str>, control: El) -> El {
    let mut head = row().w_full().center_y().justify_between().child(
        text(label)
            .font(sans(11.5, 500.0, 15.0, 0.0))
            .color(t.text_2),
    );
    if let Some(opt_text) = opt {
        head = head.child(
            text(opt_text)
                .font(sans(11.0, 400.0, 15.0, 0.0))
                .color(t.text_3)
                .truncate(),
        );
    }
    col()
        .w_full()
        .min_w(0.0)
        .gap(5.0)
        .child(head)
        .child(control)
}

fn modal_head(
    t: &Tokens,
    title: &str,
    sub: &str,
    close_key: &str,
    on_close: impl Fn(&mut AppState) + 'static,
) -> El {
    row()
        .w_full()
        .gap(12.0)
        .items_start()
        .justify_between()
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(3.0)
                .child(
                    text(title)
                        .font(sans(17.0, 600.0, 22.0, -0.02))
                        .color(t.text),
                )
                .child(
                    text(sub)
                        .font(sans(12.0, 400.0, 17.0, 0.0))
                        .color(t.text_3)
                        .wrap(),
                ),
        )
        .child(
            close_button(t, close_key, texts::CLOSE.get(t.lang), CloseSize::Sm).on_press(on_close),
        )
}

/* ============================================================
1. NEW / EDIT BOT MODAL (exact Agent Avatar Creator + single Provider/Model/Effort picker)
============================================================ */

fn bot_edit_modal(s: &AppState, cx: &Cx<AppState>, t: &Tokens) -> Option<El> {
    if !s.panel.bots.bot_editor.open {
        return None;
    }
    let ed = &s.panel.bots.bot_editor;
    let is_edit = ed.editing_id.is_some();
    let title = if is_edit {
        texts::EDIT_BOT.get(t.lang)
    } else {
        texts::NEW_BOT.get(t.lang)
    };
    let (win_w, win_h) = cx.window_size();

    let display_name = {
        let trimmed = ed.name.text.trim();
        if trimmed.is_empty() {
            texts::DEFAULT_BOT_NAME.to_owned()
        } else {
            trimmed.to_owned()
        }
    };
    let state = s.client.state();
    let provider_id = ui::canonical_provider_id(&ed.provider);
    let provider_info = state
        .providers
        .providers
        .iter()
        .find(|p| ui::canonical_provider_id(&p.id) == provider_id);
    let config_default_model = state
        .settings
        .providers
        .iter()
        .find(|p| ui::canonical_provider_id(&p.id) == provider_id)
        .map(|p| p.default_model.as_str())
        .unwrap_or("");
    let effective_model = if !ed.model.trim().is_empty() {
        ed.model.trim()
    } else {
        config_default_model.trim()
    };
    let reconciled_effort =
        mh_protocol::providers::reconcile_effort_for(provider_info, effective_model, &ed.effort)
            .unwrap_or_default();

    let avatar_creator = avatar_creator::avatar_creator(
        s,
        t,
        AvatarTarget::Bot,
        &ed.avatar,
        display_name,
        provider_id,
        &ed.model,
        &reconciled_effort,
    );

    let name_input = text_field(
        t,
        "bot-edit-name",
        &ed.name,
        texts::FIELD_NAME.get(t.lang),
        texts::DEFAULT_BOT_NAME,
        false,
        |s: &mut AppState| &mut s.panel.bots.bot_editor.name,
    );
    let role_input = text_field(
        t,
        "bot-edit-role",
        &ed.role,
        texts::FIELD_ROLE.get(t.lang),
        texts::ROLE_PLACEHOLDER.get(t.lang),
        false,
        |s: &mut AppState| &mut s.panel.bots.bot_editor.role,
    );

    let provider_control = provider_picker::build(PickerSpec {
        state,
        t,
        labels: PickerLabels {
            trigger_title: texts::PROVIDER_AND_MODEL.get(t.lang),
            provider: panel_texts::PROVIDER.get(t.lang),
            model: panel_texts::MODEL.get(t.lang),
            own_model: panel_texts::OWN_MODEL.get(t.lang),
            search_models: panel_texts::SEARCH_MODELS.get(t.lang),
            clear_search: panel_texts::CLEAR_SEARCH.get(t.lang),
            no_matching_models: panel_texts::NO_MATCHING_MODELS.get(t.lang),
        },
        trigger_key: "bot-edit-provider",
        menu_key: "bot-edit-provider-menu",
        search_key: "bot-edit-model-search",
        item_prefix: "bot-edit",
        style: TriggerStyle::Field,
        side: Side::Bottom,
        align: Align::Start,
        open: ed.provider_open,
        provider_id,
        selected_model: &ed.model,
        selected_effort: &reconciled_effort,
        query: &ed.model_query,
        on_toggle: Rc::new(|s: &mut AppState| {
            s.panel.bots.bot_editor.provider_open = !s.panel.bots.bot_editor.provider_open;
        }),
        on_close: Rc::new(|s: &mut AppState| {
            s.panel.bots.bot_editor.provider_open = false;
            s.panel.bots.bot_editor.model_query = TextEdit::default();
        }),
        query_mut: Rc::new(|s: &mut AppState| &mut s.panel.bots.bot_editor.model_query),
        on_clear_query: Rc::new(|s: &mut AppState| {
            s.panel.bots.bot_editor.model_query = TextEdit::default();
        }),
        on_provider: Rc::new(|s: &mut AppState, id: String| {
            let canonical = ui::canonical_provider_id(&id).to_owned();
            let state = s.client.state();
            let default_model = state
                .settings
                .providers
                .iter()
                .find(|p| ui::canonical_provider_id(&p.id) == canonical)
                .map(|p| p.default_model.clone())
                .unwrap_or_default();
            let pinfo = state
                .providers
                .providers
                .iter()
                .find(|p| ui::canonical_provider_id(&p.id) == canonical);
            let next_effort = mh_protocol::providers::reconcile_effort_for(
                pinfo,
                &default_model,
                &s.panel.bots.bot_editor.effort,
            )
            .unwrap_or_default();
            s.panel.bots.bot_editor.model_query = TextEdit::default();
            s.panel.bots.bot_editor.provider = canonical;
            s.panel.bots.bot_editor.model = default_model;
            s.panel.bots.bot_editor.effort = next_effort;
        }),
        on_model: Rc::new(|s: &mut AppState, m: String| {
            let provider = ui::canonical_provider_id(&s.panel.bots.bot_editor.provider).to_owned();
            let pinfo = s
                .client
                .state()
                .providers
                .providers
                .iter()
                .find(|p| ui::canonical_provider_id(&p.id) == provider);
            let next_effort = mh_protocol::providers::reconcile_effort_for(
                pinfo,
                &m,
                &s.panel.bots.bot_editor.effort,
            )
            .unwrap_or_default();
            s.panel.bots.bot_editor.model = m;
            s.panel.bots.bot_editor.effort = next_effort;
        }),
        on_effort: Rc::new(|s: &mut AppState, e: String| {
            s.panel.bots.bot_editor.effort = e;
        }),
    });

    let soul_input = text_area(
        t,
        "bot-edit-soul",
        &ed.soul,
        texts::SOUL.get(t.lang),
        body_regular(),
        72.0,
        |s: &mut AppState| &mut s.panel.bots.bot_editor.soul,
    );
    let instructions_input = text_area(
        t,
        "bot-edit-instructions",
        &ed.instructions,
        texts::INSTRUCTIONS_PH.get(t.lang),
        body_regular(),
        62.0,
        |s: &mut AppState| &mut s.panel.bots.bot_editor.instructions,
    );

    let mut folder_opts: Vec<(String, String)> = s
        .client
        .state()
        .settings
        .projects
        .iter()
        .map(|p| (p.id.clone(), format!("#{}", p.id)))
        .collect();
    if !ed.folder.is_empty() && !folder_opts.iter().any(|(id, _)| id == &ed.folder) {
        folder_opts.insert(0, (ed.folder.clone(), format!("#{}", ed.folder)));
    }
    let folder_current = if ed.folder.is_empty() {
        "#sonata".to_owned()
    } else {
        format!("#{}", ed.folder)
    };
    let folder_select = Select::new(
        "bot-edit-folder",
        texts::PROJECT_FOLDER.get(t.lang),
        folder_current,
        folder_opts,
        |s: &mut AppState, _| {
            s.panel.bots.bot_editor.folder_open = !s.panel.bots.bot_editor.folder_open;
        },
        |s: &mut AppState, picked, _| {
            s.panel.bots.bot_editor.folder = picked.to_owned();
            s.panel.bots.bot_editor.folder_open = false;
        },
    )
    .open(ed.folder_open)
    .menu_width(220.0)
    .build(t);

    let notif_on = ed.notifications;
    let notif_field = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(4.0)
        .child(
            text(texts::NOTIFICATIONS.get(t.lang))
                .font(sans(11.5, 500.0, 15.0, 0.0))
                .color(t.text_2),
        )
        .child(
            row()
                .w_full()
                .gap(10.0)
                .center_y()
                .justify_between()
                .child(
                    text(texts::BOT_NOTIFICATIONS_SUB.get(t.lang))
                        .font(sans(11.0, 400.0, 15.0, 0.0))
                        .color(t.text_3)
                        .wrap()
                        .grow(1.0)
                        .min_w(0.0),
                )
                .child(
                    switch(
                        t,
                        "bot-edit-notifications",
                        texts::NOTIFICATIONS.get(t.lang),
                        notif_on,
                    )
                    .on_press(|s: &mut AppState| {
                        s.panel.bots.bot_editor.notifications =
                            !s.panel.bots.bot_editor.notifications;
                    }),
                ),
        );

    let form_col = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(12.0)
        .pt(4.0)
        .child(
            row()
                .w_full()
                .gap(10.0)
                .child(el().grow(1.0).min_w(0.0).child(field_col(
                    t,
                    texts::FIELD_NAME.get(t.lang),
                    None,
                    name_input,
                )))
                .child(el().grow(1.0).min_w(0.0).child(field_col(
                    t,
                    texts::FIELD_ROLE.get(t.lang),
                    None,
                    role_input,
                ))),
        )
        .child(
            col()
                .w_full()
                .gap(4.0)
                .child(field_col(
                    t,
                    texts::PROVIDER_AND_MODEL.get(t.lang),
                    None,
                    provider_control,
                ))
                .child(
                    text(texts::PROVIDER_MODEL_HELP.get(t.lang))
                        .font(sans(11.0, 400.0, 15.0, 0.0))
                        .color(t.text_3),
                ),
        )
        .child(field_col(
            t,
            texts::SOUL.get(t.lang),
            Some(texts::SOUL_HELP.get(t.lang)),
            soul_input,
        ))
        .child(field_col(
            t,
            texts::INSTRUCTIONS.get(t.lang),
            None,
            instructions_input,
        ))
        .child(
            row()
                .w_full()
                .gap(12.0)
                .items_start()
                .child(el().grow(1.0).min_w(0.0).child(field_col(
                    t,
                    texts::PROJECT_FOLDER.get(t.lang),
                    None,
                    folder_select,
                )))
                .child(notif_field),
        );

    let footer = row()
        .w_full()
        .pt(6.0)
        .center_y()
        .justify_between()
        .child(
            Button::new("bot-edit-cancel", texts::CANCEL.get(t.lang))
                .kind(ButtonKind::Secondary)
                .size(ButtonSize::Small)
                .build(t)
                .on_press(|s: &mut AppState| {
                    s.panel.bots.bot_editor.close();
                }),
        )
        .child(
            Button::new(
                "bot-edit-submit",
                if is_edit {
                    texts::SAVE_CHANGES.get(t.lang)
                } else {
                    texts::CREATE_BOT.get(t.lang)
                },
            )
            .kind(ButtonKind::Primary)
            .size(ButtonSize::Small)
            .build(t)
            .on_press(|s: &mut AppState, tx: &mut Tx| {
                let name = s.panel.bots.bot_editor.name.text.trim().to_owned();
                if name.is_empty() {
                    s.notify(texts::NEEDS_BOT_NAME.get(s.lang()), tx);
                    return;
                }
                let ed = &s.panel.bots.bot_editor;
                let state = s.client.state();
                let canonical = ui::canonical_provider_id(&ed.provider);
                let pinfo = state
                    .providers
                    .providers
                    .iter()
                    .find(|p| ui::canonical_provider_id(&p.id) == canonical);
                let cfg_default_model = state
                    .settings
                    .providers
                    .iter()
                    .find(|p| ui::canonical_provider_id(&p.id) == canonical)
                    .map(|p| p.default_model.as_str())
                    .unwrap_or("");
                let effective_model = if !ed.model.trim().is_empty() {
                    ed.model.trim()
                } else {
                    cfg_default_model.trim()
                };
                let effort = mh_protocol::providers::reconcile_effort_for(
                    pinfo,
                    effective_model,
                    &ed.effort,
                );
                let input = BotInput {
                    id: ed.editing_id.clone(),
                    name,
                    role: ed.role.text.trim().to_owned(),
                    folder: ed.folder.clone(),
                    provider: ed.provider.clone(),
                    model: (!ed.model.trim().is_empty()).then(|| ed.model.trim().to_owned()),
                    effort,
                    shape: ed.avatar.shape.clone(),
                    color: ed.avatar.color.clone(),
                    expression: ed.avatar.expression.clone(),
                    soul: ed.soul.text.trim().to_owned(),
                    instructions: ed.instructions.text.trim().to_owned(),
                    rules: None,
                    notifications: ed.notifications,
                    paused: None,
                    pinned: None,
                    self_learning: None,
                    override_local_setup: None,
                };
                s.panel.bots.bot_editor.close();
                s.client
                    .send(Workspace::Agents(AgentCommand::UpsertBot(Box::new(input))));
                s.notify(texts::BOT_SAVED.get(s.lang()), tx);
            }),
        );

    let card = modal(t, "bot-edit-modal", title)
        .w((win_w - 48.0).clamp(640.0, 892.0))
        .max_h((win_h - 64.0).max(520.0))
        .modal_tx(true, |s: &mut AppState, _| {
            s.panel.bots.bot_editor.close();
        })
        .modal_scope(crate::app::BELOW_TOPBAR)
        .on_escape(|s: &mut AppState, _| {
            s.panel.bots.bot_editor.close();
        })
        .child(
            col()
                .w_full()
                .min_h(0.0)
                .padding(22.0)
                .gap(14.0)
                .scroll(ScrollSpec::default())
                .child(modal_head(
                    t,
                    title,
                    texts::BOT_SUB.get(t.lang),
                    "bot-edit-close",
                    |s| {
                        s.panel.bots.bot_editor.close();
                    },
                ))
                .child(
                    row()
                        .w_full()
                        .gap(26.0)
                        .items_start()
                        .child(avatar_creator)
                        .child(form_col),
                )
                .child(footer),
        );

    Some(
        el().key("bot-edit-scrim-layer")
            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .center()
            .child(modal_backdrop("bot-edit-scrim"))
            .child(card),
    )
}

/* ============================================================
2. NEW / EDIT BOT GROUP MODAL
============================================================ */

fn group_edit_modal(s: &AppState, cx: &Cx<AppState>, t: &Tokens) -> Option<El> {
    if !s.panel.bots.group_editor.open {
        return None;
    }
    let ge = &s.panel.bots.group_editor;
    let is_edit = ge.editing_id.is_some();
    let title = if is_edit {
        texts::EDIT_BOT_GROUP.get(t.lang)
    } else {
        texts::NEW_BOT_GROUP.get(t.lang)
    };
    let (win_w, win_h) = cx.window_size();
    let state = s.client.state();
    let bots: Vec<&Agent> = state.agents.bots().collect();

    let name_input = text_field(
        t,
        "bot-group-edit-name",
        &ge.name,
        texts::FIELD_NAME.get(t.lang),
        texts::GROUP_NAME_PLACEHOLDER.get(t.lang),
        false,
        |s: &mut AppState| &mut s.panel.bots.group_editor.name,
    );

    let mut folder_opts: Vec<(String, String)> = state
        .settings
        .projects
        .iter()
        .map(|p| (p.id.clone(), format!("#{}", p.id)))
        .collect();
    if !ge.folder.is_empty() && !folder_opts.iter().any(|(id, _)| id == &ge.folder) {
        folder_opts.insert(0, (ge.folder.clone(), format!("#{}", ge.folder)));
    }
    let folder_current = if ge.folder.is_empty() {
        "#sonata".to_owned()
    } else {
        format!("#{}", ge.folder)
    };
    let folder_select = Select::new(
        "bot-group-edit-folder",
        texts::PROJECT_FOLDER.get(t.lang),
        folder_current,
        folder_opts,
        |s: &mut AppState, _| {
            s.panel.bots.group_editor.folder_open = !s.panel.bots.group_editor.folder_open;
        },
        |s: &mut AppState, picked, _| {
            s.panel.bots.group_editor.folder = picked.to_owned();
            s.panel.bots.group_editor.folder_open = false;
        },
    )
    .open(ge.folder_open)
    .menu_width(220.0)
    .build(t);

    let member_rows = bots.iter().map(|bot| {
        let selected = ge.members.contains(&bot.id);
        let role = bot.bot.as_ref().map(|c| c.role.as_str()).unwrap_or("");
        let provider_id = ui::canonical_provider_id(&bot.provider);
        let model_info = provider_picker::active_model_info(
            state,
            provider_id,
            bot.model.as_deref().unwrap_or(""),
        );
        let bid = bot.id.clone();
        row()
            .key(format!("bot-group-member-opt-{}", bot.id))
            .role("checkbox")
            .checked(selected)
            .w_full()
            .px(8.0)
            .py(6.0)
            .gap(9.0)
            .center_y()
            .radius(9.0)
            .fill(if selected {
                t.selected
            } else {
                Color::TRANSPARENT
            })
            .hover_fill(t.hover)
            .cursor(Cursor::Pointer)
            .child(avatar::chief(&bot.bot_avatar(), 25.0))
            .child(
                col()
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(1.0)
                    .child(
                        text(bot.name.clone())
                            .font(sans(12.5, 600.0, 16.0, -0.005))
                            .color(t.text),
                    )
                    .child(
                        text(format!("{role} · #{}", bot.folder))
                            .font(sans(11.0, 400.0, 14.0, 0.0))
                            .color(t.text_3)
                            .truncate(),
                    ),
            )
            .child(
                row()
                    .gap(5.0)
                    .center_y()
                    .shrink()
                    .help(model_info.full)
                    .child(ui::provider_icon(t, provider_id, 11.0).shrink())
                    .child(
                        text(model_info.name)
                            .font(sans(11.0, 400.0, 14.0, 0.0))
                            .color(t.text_3)
                            .max_w(160.0)
                            .truncate(),
                    ),
            )
            .child(
                el().size(17.0, 17.0)
                    .radius(8.5)
                    .center()
                    .fill(if selected { t.text } else { Color::TRANSPARENT })
                    .border(
                        1.5,
                        if selected {
                            t.text
                        } else {
                            t.board.border_button_default
                        },
                    )
                    .children(
                        selected.then(|| icon(&icons::CHECK, 11.0).color(t.sheet).a11y_hidden()),
                    ),
            )
            .on_press(move |s: &mut AppState| {
                if !s.panel.bots.group_editor.members.remove(&bid) {
                    s.panel.bots.group_editor.members.insert(bid.clone());
                } else if s.panel.bots.group_editor.supervisor.as_deref() == Some(bid.as_str()) {
                    s.panel.bots.group_editor.supervisor = None;
                }
            })
    });

    let member_list = if bots.is_empty() {
        el().w_full()
            .py(18.0)
            .px(12.0)
            .center()
            .radius(12.0)
            .border(1.0, t.board.border_button_default)
            .child(
                text(texts::NO_BOTS_FOR_GROUP.get(t.lang))
                    .font(sans(12.0, 400.0, 17.0, 0.0))
                    .color(t.text_3),
            )
    } else {
        col()
            .w_full()
            .max_h(232.0)
            .padding(5.0)
            .gap(2.0)
            .radius(12.0)
            .border(1.0, t.board.border_button_default)
            .scroll(ScrollSpec::default())
            .children(member_rows)
    };

    let rules_input = text_area(
        t,
        "bot-group-edit-rules",
        &ge.rules,
        texts::GROUP_RULES.get(t.lang),
        body_regular(),
        68.0,
        |s: &mut AppState| &mut s.panel.bots.group_editor.rules,
    );

    let mut sup_opts: Vec<(String, String)> = vec![(String::new(), texts::NONE.get(t.lang).into())];
    for bot in &bots {
        if ge.members.contains(&bot.id) {
            sup_opts.push((bot.id.clone(), bot.name.clone()));
        }
    }
    let sup_current = ge
        .supervisor
        .as_deref()
        .and_then(|sid| bots.iter().find(|b| b.id == sid).map(|b| b.name.clone()))
        .unwrap_or_else(|| texts::NONE.get(t.lang).into());
    let sup_select = Select::new(
        "bot-group-edit-supervisor",
        texts::SUPERVISOR.get(t.lang),
        sup_current,
        sup_opts,
        |s: &mut AppState, _| {
            s.panel.bots.group_editor.supervisor_open = !s.panel.bots.group_editor.supervisor_open;
        },
        |s: &mut AppState, picked, _| {
            s.panel.bots.group_editor.supervisor = (!picked.is_empty()).then(|| picked.to_owned());
            s.panel.bots.group_editor.supervisor_open = false;
        },
    )
    .open(ge.supervisor_open)
    .menu_width(220.0)
    .build(t);

    let notif_on = ge.notifications;
    let footer = row()
        .w_full()
        .pt(6.0)
        .center_y()
        .justify_between()
        .child(
            Button::new("bot-group-edit-cancel", texts::CANCEL.get(t.lang))
                .kind(ButtonKind::Secondary)
                .size(ButtonSize::Small)
                .build(t)
                .on_press(|s: &mut AppState| {
                    s.panel.bots.group_editor.close();
                }),
        )
        .child(
            Button::new(
                "bot-group-edit-submit",
                if is_edit {
                    texts::SAVE_CHANGES.get(t.lang)
                } else {
                    texts::CREATE_GROUP.get(t.lang)
                },
            )
            .kind(ButtonKind::Primary)
            .size(ButtonSize::Small)
            .build(t)
            .on_press(|s: &mut AppState, tx: &mut Tx| {
                let name = s.panel.bots.group_editor.name.text.trim().to_owned();
                if name.is_empty() {
                    s.notify(panel_texts::NEEDS_GROUP_NAME.get(s.lang()), tx);
                    return;
                }
                let members: Vec<String> =
                    s.panel.bots.group_editor.members.iter().cloned().collect();
                if members.is_empty() {
                    s.notify(texts::NEEDS_GROUP_MEMBERS.get(s.lang()), tx);
                    return;
                }
                let id = s.panel.bots.group_editor.editing_id.clone();
                let chief = s
                    .panel
                    .bots
                    .group_editor
                    .supervisor
                    .clone()
                    .filter(|sup| members.contains(sup));
                let rules = s.panel.bots.group_editor.rules.text.trim().to_owned();
                let project = (!s.panel.bots.group_editor.folder.trim().is_empty())
                    .then(|| s.panel.bots.group_editor.folder.trim().to_owned());
                let notifications = s.panel.bots.group_editor.notifications;
                s.panel.bots.group_editor.close();
                s.client.send(Workspace::Agents(AgentCommand::UpsertGroup {
                    id,
                    name,
                    members,
                    chief,
                    rules: Some(rules),
                    project,
                    is_bot_group: true,
                    notifications: Some(notifications),
                }));
            }),
        );

    let members_opt = format!(
        "{} · {}",
        texts::selected_count(t.lang, ge.members.len()),
        texts::GROUP_MEMBER_HINT.get(t.lang)
    );

    let card =
        modal(t, "bot-group-edit-modal", title)
            .w((win_w - 48.0).clamp(480.0, 620.0))
            .max_h((win_h - 64.0).max(520.0))
            .modal_tx(true, |s: &mut AppState, _| {
                s.panel.bots.group_editor.close();
            })
            .modal_scope(crate::app::BELOW_TOPBAR)
            .on_escape(|s: &mut AppState, _| {
                s.panel.bots.group_editor.close();
            })
            .child(
                col()
                    .w_full()
                    .min_h(0.0)
                    .padding(22.0)
                    .gap(12.0)
                    .scroll(ScrollSpec::default())
                    .child(modal_head(
                        t,
                        title,
                        texts::GROUP_SUB.get(t.lang),
                        "bot-group-edit-close",
                        |s| {
                            s.panel.bots.group_editor.close();
                        },
                    ))
                    .child(
                        row()
                            .w_full()
                            .gap(10.0)
                            .child(el().grow(1.0).min_w(0.0).child(field_col(
                                t,
                                texts::FIELD_NAME.get(t.lang),
                                None,
                                name_input,
                            )))
                            .child(el().grow(1.0).min_w(0.0).child(field_col(
                                t,
                                texts::PROJECT_FOLDER.get(t.lang),
                                None,
                                folder_select,
                            ))),
                    )
                    .child(field_col(
                        t,
                        texts::GROUP_MEMBERS.get(t.lang),
                        Some(&members_opt),
                        member_list,
                    ))
                    .child(field_col(
                        t,
                        texts::GROUP_RULES.get(t.lang),
                        None,
                        rules_input,
                    ))
                    .child(
                        row()
                            .w_full()
                            .gap(12.0)
                            .items_start()
                            .child(el().grow(1.0).min_w(0.0).child(field_col(
                                t,
                                texts::SUPERVISOR.get(t.lang),
                                Some(texts::OPTIONAL.get(t.lang)),
                                sup_select,
                            )))
                            .child(
                                col()
                                    .grow(1.0)
                                    .min_w(0.0)
                                    .gap(4.0)
                                    .child(
                                        text(texts::NOTIFICATIONS.get(t.lang))
                                            .font(sans(11.5, 500.0, 15.0, 0.0))
                                            .color(t.text_2),
                                    )
                                    .child(
                                        row()
                                            .w_full()
                                            .gap(10.0)
                                            .center_y()
                                            .justify_between()
                                            .child(
                                                text(texts::BOT_NOTIFICATIONS_SUB.get(t.lang))
                                                    .font(sans(11.0, 400.0, 15.0, 0.0))
                                                    .color(t.text_3)
                                                    .wrap()
                                                    .grow(1.0)
                                                    .min_w(0.0),
                                            )
                                            .child(
                                                switch(
                                                    t,
                                                    "bot-group-edit-notif",
                                                    texts::NOTIFICATIONS.get(t.lang),
                                                    notif_on,
                                                )
                                                .on_press(|s: &mut AppState| {
                                                    s.panel.bots.group_editor.notifications =
                                                        !s.panel.bots.group_editor.notifications;
                                                }),
                                            ),
                                    ),
                            ),
                    )
                    .child(
                        text(texts::SUPERVISOR_HELP.get(t.lang))
                            .font(sans(11.0, 400.0, 15.0, 0.0))
                            .color(t.text_3),
                    )
                    .child(footer),
            );

    Some(
        el().key("bot-group-edit-scrim-layer")
            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .center()
            .child(modal_backdrop("bot-group-edit-scrim"))
            .child(card),
    )
}

/* ============================================================
3. NEW / EDIT RECURRING TASK MODAL
============================================================ */

fn task_editor_modal(s: &AppState, cx: &Cx<AppState>, t: &Tokens) -> Option<El> {
    if !s.panel.bots.task_editor.open {
        return None;
    }
    let te = &s.panel.bots.task_editor;
    let is_edit = te.editing_id.is_some();
    let title = if is_edit {
        texts::EDIT_RECURRING_TASK.get(t.lang)
    } else {
        texts::NEW_RECURRING_TASK.get(t.lang)
    };
    let (win_w, win_h) = cx.window_size();
    let state = s.client.state();

    let (target_name, target_folder) = match te.target.as_ref() {
        Some(TaskTarget::Bot { bot_id }) => state
            .agents
            .bots()
            .find(|b| b.id == *bot_id)
            .map(|b| (b.name.clone(), b.folder.clone()))
            .unwrap_or_else(|| (texts::BOT_FALLBACK.get(t.lang).into(), "sonata".into())),
        Some(TaskTarget::Group { group_id, .. }) => state
            .agents
            .bot_groups()
            .find(|g| g.id == *group_id)
            .map(|g| {
                (
                    g.name.clone(),
                    g.project.clone().unwrap_or_else(|| "sonata".into()),
                )
            })
            .unwrap_or_else(|| (texts::GROUP_FALLBACK.get(t.lang).into(), "sonata".into())),
        None => (texts::DEFAULT_BOT_NAME.into(), "sonata".into()),
    };

    let name_input = text_field(
        t,
        "task-ed-name",
        &te.name,
        texts::FIELD_NAME.get(t.lang),
        texts::TASK_NAME_PLACEHOLDER.get(t.lang),
        false,
        |s: &mut AppState| &mut s.panel.bots.task_editor.name,
    );

    let prompt_input = text_area(
        t,
        "task-ed-prompt",
        &te.prompt,
        texts::FIELD_PROMPT.get(t.lang),
        body_regular(),
        76.0,
        |s: &mut AppState| &mut s.panel.bots.task_editor.prompt,
    );

    let presets = [
        SchedulePreset::Daily,
        SchedulePreset::Weekdays,
        SchedulePreset::Weekly,
        SchedulePreset::Monthly,
        SchedulePreset::Custom,
    ];
    let preset_pills = row().gap(4.0).children(presets.into_iter().map(|preset| {
        let active = te.preset == preset;
        let label = texts::preset_label(t.lang, preset);
        el().key(format!("task-preset-{preset:?}"))
            .role("radio")
            .checked(active)
            .h(26.0)
            .px(10.0)
            .center()
            .radius(8.0)
            .fill(if active { t.text } else { t.chip })
            .cursor(Cursor::Pointer)
            .child(
                text(label)
                    .font(sans(11.5, 500.0, 15.0, 0.0))
                    .color(if active { t.sheet } else { t.text_2 }),
            )
            .on_press(move |s: &mut AppState| {
                let prev_preset = s.panel.bots.task_editor.preset;
                s.panel.bots.task_editor.preset = preset;
                if preset != SchedulePreset::Custom {
                    s.panel.bots.task_editor.interval_hours = None;
                    s.panel.bots.task_editor.window_start_hour = None;
                    s.panel.bots.task_editor.window_end_hour = None;
                }
                s.panel.bots.task_editor.days = match preset {
                    SchedulePreset::Daily => [0, 1, 2, 3, 4, 5, 6].into_iter().collect(),
                    SchedulePreset::Weekdays => [0, 1, 2, 3, 4].into_iter().collect(),
                    SchedulePreset::Weekly => [0].into_iter().collect(),
                    SchedulePreset::Monthly => {
                        if prev_preset == SchedulePreset::Monthly
                            && !s.panel.bots.task_editor.days.is_empty()
                        {
                            s.panel.bots.task_editor.days.clone()
                        } else {
                            [1].into_iter().collect()
                        }
                    }
                    SchedulePreset::Custom => {
                        if prev_preset == SchedulePreset::Monthly {
                            [0, 1, 2, 3, 4].into_iter().collect()
                        } else {
                            s.panel
                                .bots
                                .task_editor
                                .days
                                .iter()
                                .copied()
                                .filter(|&d| d <= 6)
                                .collect()
                        }
                    }
                };
            })
    }));

    let now = s.now_ms(cx);
    let (today_y, today_m, today_d, _, _, _) =
        mh_protocol::agents::TaskSchedule::local_parts(now, &te.timezone);

    let day_letters = texts::day_letters(t.lang);
    let monthly_grid = (te.preset == SchedulePreset::Monthly).then(|| {
        let (view_year, view_month) = te.calendar_month.unwrap_or((today_y, today_m));
        let last_day =
            mh_protocol::agents::TaskSchedule::days_in_month(view_year, view_month) as u8;
        let selected_list: Vec<u8> = te.days.iter().copied().collect();
        let selected_summary = texts::monthly_days_csv(&selected_list);
        let opt_label = (!selected_summary.is_empty()).then_some(selected_summary);

        let selected_in_month: std::collections::HashSet<u8> = te
            .days
            .iter()
            .copied()
            .filter(|&d| d >= 1 && d <= last_day)
            .collect();
        let mut clamped_in_month = std::collections::HashSet::new();
        if te.days.iter().any(|&d| d > last_day) && !selected_in_month.contains(&last_day) {
            clamped_in_month.insert(last_day);
        }

        let calendar = DateCalendar::new("task-monthly-calendar", view_year, view_month)
            .day_key_prefix("task-dom")
            .selected_days(selected_in_month)
            .clamped_days(clamped_in_month)
            .today(Some((today_y, today_m, today_d)))
            .show_today(true)
            .full_width(true)
            .compact(true)
            .on_prev(move |s: &mut AppState| {
                let (cy, cm) = s
                    .panel
                    .bots
                    .task_editor
                    .calendar_month
                    .unwrap_or((today_y, today_m));
                s.panel.bots.task_editor.calendar_month = Some(shift_month(cy, cm, -1));
            })
            .on_next(move |s: &mut AppState| {
                let (cy, cm) = s
                    .panel
                    .bots
                    .task_editor
                    .calendar_month
                    .unwrap_or((today_y, today_m));
                s.panel.bots.task_editor.calendar_month = Some(shift_month(cy, cm, 1));
            })
            .on_day(|s: &mut AppState, day| {
                if !s.panel.bots.task_editor.days.remove(&day) {
                    s.panel.bots.task_editor.days.insert(day);
                }
            })
            .build(t);

        let extra_days_row = (last_day < 31).then(|| {
            row()
                .key("task-ed-extra-days")
                .w_full()
                .gap(6.0)
                .center_y()
                .child(
                    text(texts::LONGER_MONTHS_DAYS.get(t.lang))
                        .font(sans(11.0, 400.0, 15.0, 0.0))
                        .color(t.text_3),
                )
                .children(((last_day + 1)..=31).map(|day| {
                    let on = te.days.contains(&day);
                    let mut pill = el()
                        .key(format!("task-dom-{day}"))
                        .role("checkbox")
                        .checked(on)
                        .label(day.to_string())
                        .size(32.0, 32.0)
                        .center()
                        .radius(8.0)
                        .focusable(true)
                        .focus_ring(2.0, 0.0, t.board.border_focus_ring)
                        .fill(if on {
                            t.board.date_range_edge_background
                        } else {
                            t.board.background_secondary_default
                        })
                        .cursor(Cursor::Pointer)
                        .child(
                            text(day.to_string())
                                .font(body_medium())
                                .color(t.board.text_primary)
                                .a11y_hidden(),
                        )
                        .on_press(move |s: &mut AppState| {
                            if !s.panel.bots.task_editor.days.remove(&day) {
                                s.panel.bots.task_editor.days.insert(day);
                            }
                        });
                    if !on {
                        let hover_curve =
                            rune::Curve::tween(0.15, rune::Easing::cubic(0.4, 0.0, 0.2, 1.0));
                        pill = pill
                            .hover_fill(t.board.background_secondary_hover)
                            .hover_motion(hover_curve, hover_curve);
                    }
                    pill
                }))
        });

        col()
            .key("task-ed-monthly-section")
            .w_full()
            .gap(6.0)
            .child(field_col(
                t,
                texts::FIELD_DAYS_OF_MONTH.get(t.lang),
                opt_label.as_deref(),
                calendar,
            ))
            .children(extra_days_row)
            .child(
                text(texts::MONTHLY_END_OF_MONTH_HINT.get(t.lang))
                    .key("task-ed-monthly-hint")
                    .font(sans(11.0, 400.0, 15.0, 0.0))
                    .color(t.text_3),
            )
    });

    let weekday_control = (te.preset != SchedulePreset::Monthly).then(|| {
        row().gap(4.0).children((0..7u8).map(|idx| {
            let on = te.days.contains(&idx);
            el().key(format!("task-day-{idx}"))
                .role("checkbox")
                .checked(on)
                .size(28.0, 27.0)
                .center()
                .radius(8.0)
                .fill(if on { t.selected } else { t.chip })
                .border(
                    if on { 1.0 } else { 0.0 },
                    if on { t.line } else { Color::TRANSPARENT },
                )
                .cursor(Cursor::Pointer)
                .child(
                    text(day_letters[idx as usize])
                        .font(sans(11.5, 500.0, 15.0, 0.0))
                        .color(if on { t.text } else { t.text_3 }),
                )
                .on_press(move |s: &mut AppState| {
                    if !s.panel.bots.task_editor.days.remove(&idx) {
                        s.panel.bots.task_editor.days.insert(idx);
                    }
                })
        }))
    });

    let time_opts: Vec<(String, String)> = (0..24u8)
        .map(|h| (h.to_string(), format!("{h}:{:02}", te.minute)))
        .collect();
    let time_select = Select::new(
        "task-ed-time",
        texts::FIELD_TIME.get(t.lang),
        format!("{}:{:02}", te.hour, te.minute),
        time_opts,
        |s: &mut AppState, _| {
            s.panel.bots.task_editor.time_open = !s.panel.bots.task_editor.time_open;
        },
        |s: &mut AppState, picked, _| {
            if let Ok(h) = picked.parse::<u8>() {
                s.panel.bots.task_editor.hour = h.min(23);
            }
            s.panel.bots.task_editor.time_open = false;
        },
    )
    .open(te.time_open)
    .menu_width(140.0)
    .build(t);

    let tz_opts = texts::timezone_options();
    let tz_select = Select::new(
        "task-ed-tz",
        texts::FIELD_TIMEZONE.get(t.lang),
        te.timezone.clone(),
        tz_opts,
        |s: &mut AppState, _| {
            s.panel.bots.task_editor.timezone_open = !s.panel.bots.task_editor.timezone_open;
        },
        |s: &mut AppState, picked, _| {
            s.panel.bots.task_editor.timezone = picked.to_owned();
            s.panel.bots.task_editor.timezone_open = false;
        },
    )
    .open(te.timezone_open)
    .menu_width(160.0)
    .build(t);

    let draft_schedule = te.schedule();
    let preview_str = if te.preset == SchedulePreset::Monthly && draft_schedule.days.is_empty() {
        texts::PICK_MONTHLY_DAY.get(t.lang).to_owned()
    } else if let Some(next_ts) = draft_schedule.next_run_at(now) {
        format!(
            "{}: {} ({})",
            texts::NEXT.get(t.lang),
            texts::format_relative_next(t.lang, next_ts, now, &draft_schedule),
            te.timezone
        )
    } else {
        format!(
            "{}: {} ({})",
            texts::NEXT.get(t.lang),
            texts::format_schedule(t.lang, &draft_schedule),
            te.timezone
        )
    };
    let notify_on = te.notify;
    let preview_bar = row()
        .w_full()
        .px(11.0)
        .py(9.0)
        .gap(12.0)
        .center_y()
        .justify_between()
        .radius(11.0)
        .fill(t.chip)
        .child(
            row()
                .gap(8.0)
                .center_y()
                .min_w(0.0)
                .child(icon(&icons::CLOCK, 14.0).color(t.text_3).a11y_hidden())
                .child(
                    text(preview_str)
                        .font(sans(12.0, 500.0, 16.0, 0.0))
                        .color(t.text)
                        .truncate(),
                ),
        )
        .child(
            row()
                .gap(8.0)
                .center_y()
                .shrink()
                .child(
                    text(texts::NOTIFY_ON_FINISH.get(t.lang))
                        .font(sans(11.5, 400.0, 15.0, 0.0))
                        .color(t.text_3),
                )
                .child(
                    switch(
                        t,
                        "task-ed-notify",
                        texts::NOTIFY_ON_FINISH.get(t.lang),
                        notify_on,
                    )
                    .on_press(|s: &mut AppState| {
                        s.panel.bots.task_editor.notify = !s.panel.bots.task_editor.notify;
                    }),
                ),
        );

    let footer = row()
        .w_full()
        .pt(6.0)
        .center_y()
        .justify_between()
        .child(
            Button::new("task-ed-test", texts::TEST_NOW.get(t.lang))
                .kind(ButtonKind::Secondary)
                .size(ButtonSize::Small)
                .leading_icon(&icons::PLAY_FILL)
                .build(t)
                .on_press(|s: &mut AppState, tx: &mut Tx| {
                    if let Some(id) = s.panel.bots.task_editor.editing_id.clone() {
                        s.client
                            .send(Workspace::Agents(AgentCommand::RunScheduledTaskNow { id }));
                        s.notify(texts::TASK_STARTED.get(s.lang()), tx);
                    } else {
                        save_task_from_editor(s, true, tx);
                    }
                }),
        )
        .child(
            row()
                .gap(8.0)
                .center_y()
                .child(
                    Button::new("task-ed-cancel", texts::CANCEL.get(t.lang))
                        .kind(ButtonKind::Secondary)
                        .size(ButtonSize::Small)
                        .build(t)
                        .on_press(|s: &mut AppState| {
                            s.panel.bots.task_editor.close();
                        }),
                )
                .child(
                    Button::new(
                        "task-ed-submit",
                        if is_edit {
                            texts::SAVE_CHANGES.get(t.lang)
                        } else {
                            texts::CREATE_TASK.get(t.lang)
                        },
                    )
                    .kind(ButtonKind::Primary)
                    .size(ButtonSize::Small)
                    .build(t)
                    .on_press(|s: &mut AppState, tx: &mut Tx| {
                        save_task_from_editor(s, false, tx);
                    }),
                ),
        );

    let assignees_field = match te.target.as_ref() {
        Some(TaskTarget::Group { group_id, .. }) => state
            .agents
            .bot_groups()
            .find(|g| g.id == *group_id)
            .map(|grp| {
                let all_selected = te.assignees.is_empty();
                let mut chips = row().gap(6.0).center_y().child(
                    el().key("task-assignee-everyone")
                        .role("checkbox")
                        .checked(all_selected)
                        .h(26.0)
                        .px(10.0)
                        .center()
                        .radius(8.0)
                        .fill(if all_selected { t.text } else { t.chip })
                        .cursor(Cursor::Pointer)
                        .child(
                            text(texts::EVERYONE.get(t.lang))
                                .font(sans(11.5, 500.0, 15.0, 0.0))
                                .color(if all_selected { t.sheet } else { t.text_2 }),
                        )
                        .on_press(|s: &mut AppState| {
                            s.panel.bots.task_editor.assignees.clear();
                        }),
                );
                for mid in &grp.members {
                    if let Some(bot) = state
                        .agents
                        .bots()
                        .find(|b| b.id == *mid || b.name.eq_ignore_ascii_case(mid))
                    {
                        let on = te.assignees.contains(&bot.id);
                        let bid = bot.id.clone();
                        chips = chips.child(
                            row()
                                .key(format!("task-assignee-{}", bot.id))
                                .role("checkbox")
                                .checked(on)
                                .h(26.0)
                                .pl(5.0)
                                .pr(9.0)
                                .gap(5.0)
                                .center_y()
                                .radius(8.0)
                                .fill(if on { t.selected } else { t.chip })
                                .border(
                                    if on { 1.0 } else { 0.0 },
                                    if on { t.line } else { Color::TRANSPARENT },
                                )
                                .cursor(Cursor::Pointer)
                                .child(avatar::chief(&bot.bot_avatar(), 17.0))
                                .child(
                                    text(bot.name.clone())
                                        .font(sans(11.5, 500.0, 15.0, 0.0))
                                        .color(if on { t.text } else { t.text_2 }),
                                )
                                .on_press(move |s: &mut AppState| {
                                    if !s.panel.bots.task_editor.assignees.remove(&bid) {
                                        s.panel.bots.task_editor.assignees.insert(bid.clone());
                                    }
                                }),
                        );
                    }
                }
                field_col(t, texts::ASSIGNED_TO.get(t.lang), None, chips)
            }),
        _ => None,
    };

    let card = modal(t, "task-editor-modal", title)
        .w((win_w - 48.0).clamp(480.0, 620.0))
        .max_h((win_h - 64.0).max(480.0))
        .modal_tx(true, |s: &mut AppState, _| {
            s.panel.bots.task_editor.close();
        })
        .modal_scope(crate::app::BELOW_TOPBAR)
        .on_escape(|s: &mut AppState, _| {
            s.panel.bots.task_editor.close();
        })
        .child(
            col()
                .w_full()
                .min_h(0.0)
                .padding(22.0)
                .gap(12.0)
                .child(modal_head(
                    t,
                    title,
                    &texts::task_editor_sub(t.lang, &target_name, &target_folder),
                    "task-ed-close",
                    |s| {
                        s.panel.bots.task_editor.close();
                    },
                ))
                .child(
                    col()
                        .key("task-ed-scroll-body")
                        .w_full()
                        .min_h(0.0)
                        .gap(12.0)
                        .scroll(ScrollSpec::default())
                        .child(el().key("task-ed-name-field").w_full().child(field_col(
                            t,
                            texts::FIELD_NAME.get(t.lang),
                            None,
                            name_input,
                        )))
                        .children(
                            assignees_field
                                .map(|f| el().key("task-ed-assignees").w_full().child(f)),
                        )
                        .child(
                            col()
                                .key("task-ed-prompt-field")
                                .w_full()
                                .gap(4.0)
                                .child(field_col(
                                    t,
                                    texts::FIELD_PROMPT.get(t.lang),
                                    None,
                                    prompt_input,
                                ))
                                .child(
                                    text(texts::task_prompt_help(t.lang, &target_name))
                                        .font(sans(11.0, 400.0, 15.0, 0.0))
                                        .color(t.text_3),
                                ),
                        )
                        .child(el().key("task-ed-repeat-field").w_full().child(field_col(
                            t,
                            texts::FIELD_REPEAT.get(t.lang),
                            None,
                            preset_pills,
                        )))
                        .children(monthly_grid)
                        .child(if let Some(days_el) = weekday_control {
                            row()
                                .key("task-ed-schedule-row-weekdays")
                                .w_full()
                                .gap(10.0)
                                .child(el().grow(1.2).min_w(0.0).child(field_col(
                                    t,
                                    texts::FIELD_DAYS.get(t.lang),
                                    None,
                                    days_el,
                                )))
                                .child(el().grow(0.8).min_w(0.0).child(field_col(
                                    t,
                                    texts::FIELD_TIME.get(t.lang),
                                    None,
                                    time_select,
                                )))
                                .child(el().grow(0.8).min_w(0.0).child(field_col(
                                    t,
                                    texts::FIELD_TIMEZONE.get(t.lang),
                                    None,
                                    tz_select,
                                )))
                        } else {
                            row()
                                .key("task-ed-schedule-row-monthly")
                                .w_full()
                                .gap(10.0)
                                .child(el().grow(1.0).min_w(0.0).child(field_col(
                                    t,
                                    texts::FIELD_TIME.get(t.lang),
                                    None,
                                    time_select,
                                )))
                                .child(el().grow(1.0).min_w(0.0).child(field_col(
                                    t,
                                    texts::FIELD_TIMEZONE.get(t.lang),
                                    None,
                                    tz_select,
                                )))
                        })
                        .child(preview_bar.key("task-ed-preview"))
                        .child(
                            text(texts::task_notify_sub(t.lang, &target_name))
                                .key("task-ed-notify-sub")
                                .font(sans(11.0, 400.0, 15.0, 0.0))
                                .color(t.text_3),
                        ),
                )
                .child(footer),
        );

    Some(
        el().key("task-editor-scrim-layer")
            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .center()
            .child(modal_backdrop("task-editor-scrim"))
            .child(card),
    )
}

fn save_task_from_editor(s: &mut AppState, and_run: bool, tx: &mut Tx) {
    let name = s.panel.bots.task_editor.name.text.trim().to_owned();
    if name.is_empty() {
        s.notify(texts::NEEDS_TASK_NAME.get(s.lang()), tx);
        return;
    }
    let prompt = s.panel.bots.task_editor.prompt.text.trim().to_owned();
    if prompt.is_empty() {
        s.notify(texts::NEEDS_TASK_PROMPT.get(s.lang()), tx);
        return;
    }
    let target = match s.panel.bots.task_editor.target.clone() {
        Some(TaskTarget::Group { group_id, .. }) => TaskTarget::Group {
            group_id,
            assignees: s.panel.bots.task_editor.assignees.iter().cloned().collect(),
        },
        Some(other) => other,
        None => {
            if let Some(first_bot) = s.client.state().agents.bots().next() {
                TaskTarget::Bot {
                    bot_id: first_bot.id.clone(),
                }
            } else {
                return;
            }
        }
    };
    let schedule = s.panel.bots.task_editor.schedule();
    if schedule.preset == SchedulePreset::Monthly && schedule.days.is_empty() {
        s.notify(texts::NEEDS_MONTHLY_DAYS.get(s.lang()), tx);
        return;
    }
    let id = s.panel.bots.task_editor.editing_id.clone().or_else(|| {
        and_run.then(|| {
            let nanos = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0);
            format!("task-{nanos:x}")
        })
    });
    let enabled = s.panel.bots.task_editor.enabled;
    let notify = s.panel.bots.task_editor.notify;
    s.panel.bots.task_editor.close();
    s.client
        .send(Workspace::Agents(AgentCommand::UpsertScheduledTask(
            Box::new(ScheduledTaskInput {
                id: id.clone(),
                name,
                prompt,
                target,
                agent_profile: None,
                schedule,
                enabled,
                notify,
            }),
        )));
    if and_run && let Some(tid) = id {
        s.client
            .send(Workspace::Agents(AgentCommand::RunScheduledTaskNow {
                id: tid,
            }));
        s.notify(texts::TASK_STARTED.get(s.lang()), tx);
    } else {
        s.notify(texts::TASK_SAVED.get(s.lang()), tx);
    }
}

/* ============================================================
4. TASK DETAIL & RUN HISTORY MODAL
============================================================ */

fn task_history_modal(s: &AppState, cx: &Cx<AppState>, t: &Tokens) -> Option<El> {
    let task_id = s.panel.bots.task_history.as_ref()?;
    let task = s
        .client
        .state()
        .agents
        .scheduled_tasks
        .iter()
        .find(|tk| tk.id == *task_id)?;
    let (win_w, win_h) = cx.window_size();
    let now = s.now_ms(cx);
    let state = s.client.state();

    let (target_label, folder_label) = match &task.target {
        TaskTarget::Bot { bot_id } => state
            .agents
            .bots()
            .find(|b| b.id == *bot_id)
            .map(|b| (b.name.clone(), format!("#{}", b.folder)))
            .unwrap_or_else(|| (bot_id.clone(), String::new())),
        TaskTarget::Group { group_id, .. } => state
            .agents
            .bot_groups()
            .find(|g| g.id == *group_id)
            .map(|g| {
                (
                    g.name.clone(),
                    g.project
                        .as_deref()
                        .map(|p| format!("#{p}"))
                        .unwrap_or_default(),
                )
            })
            .unwrap_or_else(|| (group_id.clone(), String::new())),
    };
    let sub = format!(
        "{} ({}) · {target_label} · {folder_label}",
        texts::format_schedule(t.lang, &task.schedule),
        task.schedule.timezone
    );

    let run_id = task.id.clone();
    let toggle_id = task.id.clone();
    let del_id = task.id.clone();
    let edit_task = task.clone();
    let enabled = task.enabled;

    let head = row()
        .w_full()
        .gap(12.0)
        .items_start()
        .justify_between()
        .child(
            row()
                .gap(10.0)
                .center_y()
                .min_w(0.0)
                .child(
                    el().size(34.0, 34.0)
                        .radius(10.0)
                        .fill(t.chip)
                        .center()
                        .shrink()
                        .child(icon(&icons::REPEAT, 16.0).color(t.text_2).a11y_hidden()),
                )
                .child(
                    col()
                        .min_w(0.0)
                        .gap(2.0)
                        .child(
                            text(task.name.clone())
                                .font(sans(16.0, 600.0, 20.0, -0.015))
                                .color(t.text),
                        )
                        .child(
                            text(sub)
                                .font(sans(11.5, 400.0, 15.0, 0.0))
                                .color(t.text_3)
                                .truncate(),
                        ),
                ),
        )
        .child(
            close_button(
                t,
                "task-hist-close",
                texts::CLOSE.get(t.lang),
                CloseSize::Sm,
            )
            .on_press(|s: &mut AppState| {
                s.panel.bots.task_history = None;
            }),
        );

    let bar = row()
        .w_full()
        .center_y()
        .justify_between()
        .child(
            text(texts::RECENT_RUNS.get(t.lang))
                .font(sans(11.5, 500.0, 15.0, 0.0))
                .color(t.text_2),
        )
        .child(
            row()
                .gap(8.0)
                .center_y()
                .child(
                    Button::new("task-hist-run", texts::RUN_NOW.get(t.lang))
                        .kind(ButtonKind::Secondary)
                        .size(ButtonSize::Xs)
                        .leading_icon(&icons::PLAY_FILL)
                        .build(t)
                        .on_press(move |s: &mut AppState, tx: &mut Tx| {
                            s.client
                                .send(Workspace::Agents(AgentCommand::RunScheduledTaskNow {
                                    id: run_id.clone(),
                                }));
                            s.notify(texts::TASK_STARTED.get(s.lang()), tx);
                        }),
                )
                .child(
                    switch(t, "task-hist-switch", task.name.clone(), enabled).on_press(
                        move |s: &mut AppState| {
                            s.client.send(Workspace::Agents(
                                AgentCommand::SetScheduledTaskEnabled {
                                    id: toggle_id.clone(),
                                    enabled: !enabled,
                                },
                            ));
                        },
                    ),
                ),
        );

    let runs_list = if task.runs.is_empty() {
        el().w_full().py(24.0).center().child(
            text(texts::NO_RUNS_YET.get(t.lang))
                .font(sans(12.0, 400.0, 16.0, 0.0))
                .color(t.text_3),
        )
    } else {
        col()
            .w_full()
            .max_h(340.0)
            .scroll(ScrollSpec::default())
            .children(task.runs.iter().enumerate().map(|(idx, run)| {
                let (run_icon, run_color) = match run.status {
                    RunStatus::Done => (&icons::CHECK, t.green),
                    RunStatus::Failed => (&icons::ERROR, t.red),
                    RunStatus::Running => (&icons::CLOCK, t.amber),
                };
                let when = format!(
                    "{} · {}",
                    texts::short_date(s, t.lang, run.started_at, now),
                    texts::clock(s, run.started_at)
                );
                let dur = run
                    .duration_ms
                    .map(texts::format_duration_ms)
                    .unwrap_or_default();
                let target_clone = task.target.clone();
                let mut r = row()
                    .key(format!("hist-run-{}", run.id))
                    .w_full()
                    .py(10.0)
                    .px(2.0)
                    .gap(10.0)
                    .items_start()
                    .child(
                        el().size(22.0, 22.0)
                            .radius(11.0)
                            .fill(t.chip)
                            .center()
                            .shrink()
                            .child(icon(run_icon, 12.0).color(run_color).a11y_hidden()),
                    )
                    .child(
                        col()
                            .grow(1.0)
                            .min_w(0.0)
                            .gap(3.0)
                            .child(
                                row()
                                    .w_full()
                                    .gap(8.0)
                                    .center_y()
                                    .justify_between()
                                    .child(
                                        text(when)
                                            .font(sans(12.5, 600.0, 16.0, -0.005))
                                            .color(t.text),
                                    )
                                    .child(
                                        text(texts::OPEN_IN_CHAT.get(t.lang))
                                            .font(sans(11.5, 500.0, 15.0, 0.0))
                                            .color(t.blue)
                                            .cursor(Cursor::Pointer)
                                            .on_press(
                                                move |s: &mut AppState, tx: &mut rune::Tx| {
                                                    s.panel.bots.task_history = None;
                                                    let gscroll =
                                                        crate::shell::group_chat::GROUP_SCROLL;
                                                    match &target_clone {
                                                        TaskTarget::Bot { bot_id } => {
                                                            s.panel.bots.open_bot(bot_id.clone());
                                                            tx.scroll_to_bottom("drawer-body");
                                                        }
                                                        TaskTarget::Group { group_id, .. } => {
                                                            s.panel
                                                                .bots
                                                                .open_group(group_id.clone());
                                                            tx.scroll_to_bottom(gscroll);
                                                        }
                                                    }
                                                },
                                            ),
                                    ),
                            )
                            .child(
                                text(run.excerpt.clone())
                                    .font(sans(12.0, 400.0, 17.0, 0.0))
                                    .color(t.text_2)
                                    .wrap()
                                    .max_lines(2),
                            ),
                    )
                    .child(
                        text(dur)
                            .font(sans(11.0, 400.0, 16.0, 0.0))
                            .color(t.text_3)
                            .shrink(),
                    );
                if idx > 0 {
                    r = r
                        .border_sides([1.0, 0.0, 0.0, 0.0], t.board.separator_border)
                        .border_layout();
                }
                r
            }))
    };

    let footer = row()
        .w_full()
        .pt(6.0)
        .center_y()
        .justify_between()
        .child(
            Button::new("task-hist-delete", texts::DELETE.get(t.lang))
                .kind(ButtonKind::Danger)
                .size(ButtonSize::Small)
                .build(t)
                .on_press(move |s: &mut AppState| {
                    s.panel.bots.task_history = None;
                    s.client
                        .send(Workspace::Agents(AgentCommand::RemoveScheduledTask {
                            id: del_id.clone(),
                        }));
                }),
        )
        .child(
            row()
                .gap(8.0)
                .center_y()
                .child(
                    Button::new("task-hist-close-btn", texts::CLOSE.get(t.lang))
                        .kind(ButtonKind::Secondary)
                        .size(ButtonSize::Small)
                        .build(t)
                        .on_press(|s: &mut AppState| {
                            s.panel.bots.task_history = None;
                        }),
                )
                .child(
                    Button::new("task-hist-edit", texts::EDIT_TASK.get(t.lang))
                        .kind(ButtonKind::Primary)
                        .size(ButtonSize::Small)
                        .build(t)
                        .on_press(move |s: &mut AppState| {
                            s.panel.bots.task_history = None;
                            s.panel.bots.task_editor.open_edit(&edit_task);
                        }),
                ),
        );

    let card = modal(t, "task-history-modal", task.name.clone())
        .w((win_w - 48.0).clamp(480.0, 620.0))
        .max_h((win_h - 64.0).max(460.0))
        .modal_tx(true, |s: &mut AppState, _| {
            s.panel.bots.task_history = None;
        })
        .modal_scope(crate::app::BELOW_TOPBAR)
        .on_escape(|s: &mut AppState, _| {
            s.panel.bots.task_history = None;
        })
        .child(
            col()
                .w_full()
                .min_h(0.0)
                .padding(22.0)
                .gap(12.0)
                .child(head)
                .child(bar)
                .child(runs_list)
                .child(footer),
        );

    Some(
        el().key("task-history-scrim-layer")
            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .center()
            .child(modal_backdrop("task-history-scrim"))
            .child(card),
    )
}

/* ============================================================
5. ALL RECURRING TASKS OVERVIEW MODAL
============================================================ */

fn tasks_overview_modal(s: &AppState, cx: &mut Cx<AppState>, t: &Tokens) -> Option<El> {
    if !s.panel.bots.tasks_overview.open {
        return None;
    }
    let ov = &s.panel.bots.tasks_overview;
    let (win_w, win_h) = cx.window_size();
    let now = s.now_ms(cx);
    let state = s.client.state();
    let all_tasks = &state.agents.scheduled_tasks;

    let bot_count = all_tasks
        .iter()
        .filter(|tk| matches!(tk.target, TaskTarget::Bot { .. }))
        .count();
    let grp_count = all_tasks.len().saturating_sub(bot_count);
    let query = ov.search.text.trim().to_ascii_lowercase();

    let mut filtered: Vec<&ScheduledTask> = all_tasks
        .iter()
        .filter(|tk| match ov.filter {
            OverviewFilter::All => true,
            OverviewFilter::Bots => matches!(tk.target, TaskTarget::Bot { .. }),
            OverviewFilter::Groups => matches!(tk.target, TaskTarget::Group { .. }),
        })
        .filter(|tk| {
            if query.is_empty() {
                return true;
            }
            if tk.name.to_ascii_lowercase().contains(&query)
                || tk.prompt.to_ascii_lowercase().contains(&query)
            {
                return true;
            }
            match &tk.target {
                TaskTarget::Bot { bot_id } => state.agents.bots().any(|b| {
                    b.id == *bot_id
                        && (b.name.to_ascii_lowercase().contains(&query)
                            || b.folder.to_ascii_lowercase().contains(&query))
                }),
                TaskTarget::Group { group_id, .. } => state.agents.bot_groups().any(|g| {
                    g.id == *group_id
                        && (g.name.to_ascii_lowercase().contains(&query)
                            || g.project
                                .as_deref()
                                .is_some_and(|p| p.to_ascii_lowercase().contains(&query)))
                }),
            }
        })
        .collect();
    filtered.sort_by_key(|tk| (!tk.enabled, tk.next_run_at.unwrap_or(i64::MAX)));

    let make_filter = |kind: OverviewFilter, key: &str, label: String| {
        let active = ov.filter == kind;
        el().key(key)
            .role("tab")
            .checked(active)
            .h(25.0)
            .px(10.0)
            .center()
            .radius(7.0)
            .fill(if active { t.sheet } else { Color::TRANSPARENT })
            .cursor(Cursor::Pointer)
            .child(
                text(label)
                    .font(sans(11.5, 500.0, 15.0, 0.0))
                    .color(if active { t.text } else { t.text_3 }),
            )
            .on_press(move |s: &mut AppState| {
                s.panel.bots.tasks_overview.filter = kind;
            })
    };

    let toolbar = row()
        .w_full()
        .gap(10.0)
        .center_y()
        .justify_between()
        .child(
            row()
                .padding(3.0)
                .gap(3.0)
                .radius(9.0)
                .fill(t.chip)
                .child(make_filter(
                    OverviewFilter::All,
                    "ov-filter-all",
                    format!("{} {}", texts::OV_ALL.get(t.lang), all_tasks.len()),
                ))
                .child(make_filter(
                    OverviewFilter::Bots,
                    "ov-filter-bots",
                    format!("{} {bot_count}", texts::BOTS.get(t.lang)),
                ))
                .child(make_filter(
                    OverviewFilter::Groups,
                    "ov-filter-groups",
                    format!("{} {grp_count}", texts::OV_GROUPS.get(t.lang)),
                )),
        )
        .child(
            row()
                .gap(8.0)
                .center_y()
                .child(el().w(190.0).child(search_field(
                    t,
                    "ov-search",
                    &ov.search,
                    texts::OV_SEARCH.get(t.lang),
                    FieldSize::Small,
                    |s: &mut AppState| &mut s.panel.bots.tasks_overview.search,
                )))
                .child(
                    Button::new("ov-new-task", texts::NEW_TASK.get(t.lang))
                        .kind(ButtonKind::Primary)
                        .size(ButtonSize::Xs)
                        .leading_icon(&icons::PLUS)
                        .build(t)
                        .on_press(|s: &mut AppState, tx: &mut Tx| {
                            if let Some(first_bot) = s.client.state().agents.bots().next() {
                                let target = TaskTarget::Bot {
                                    bot_id: first_bot.id.clone(),
                                };
                                s.panel.bots.tasks_overview.open = false;
                                s.panel.bots.task_editor.open_new(target);
                            } else {
                                s.notify(texts::CREATE_BOT_FIRST.get(s.lang()), tx);
                            }
                        }),
                ),
        );

    let mut today_rows = Vec::new();
    let mut tomorrow_rows = Vec::new();
    let mut upcoming_rows = Vec::new();
    let mut paused_rows = Vec::new();
    for tk in filtered {
        if !tk.enabled {
            paused_rows.push(tk);
            continue;
        }
        let days = tk
            .next_run_at
            .or_else(|| tk.schedule.next_run_at(now))
            .map(|ts| texts::calendar_days_ahead(ts, now, &tk.schedule.timezone))
            .unwrap_or(2);
        if days <= 0 {
            today_rows.push(tk);
        } else if days == 1 {
            tomorrow_rows.push(tk);
        } else {
            upcoming_rows.push(tk);
        }
    }

    let mut timeline = col()
        .key("ov-timeline")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec::default());

    for (heading, bucket) in [
        (texts::OV_TODAY.get(t.lang), today_rows),
        (texts::OV_TOMORROW.get(t.lang), tomorrow_rows),
        (texts::OV_UPCOMING.get(t.lang), upcoming_rows),
        (texts::OV_PAUSED_GROUP.get(t.lang), paused_rows),
    ] {
        if bucket.is_empty() {
            continue;
        }
        timeline = timeline.child(
            row()
                .w_full()
                .pt(10.0)
                .pb(4.0)
                .gap(8.0)
                .center_y()
                .child(
                    text(heading)
                        .font(sans(11.0, 500.0, 14.0, 0.02))
                        .color(t.text_3),
                )
                .child(
                    el().grow(1.0)
                        .h(1.0)
                        .fill(t.board.separator_border)
                        .a11y_hidden(),
                ),
        );
        for (idx, tk) in bucket.into_iter().enumerate() {
            timeline = timeline.child(overview_row(s, t, tk, idx > 0));
        }
    }

    let active_total = all_tasks.iter().filter(|tk| tk.enabled).count();
    let paused_total = all_tasks.len().saturating_sub(active_total);

    let footer = row()
        .w_full()
        .pt(10.0)
        .center_y()
        .justify_between()
        .border_sides([1.0, 0.0, 0.0, 0.0], t.board.separator_border)
        .border_layout()
        .child(
            text(texts::active_paused_summary(
                t.lang,
                active_total,
                paused_total,
            ))
            .font(sans(11.5, 400.0, 15.0, 0.0))
            .color(t.text_3),
        )
        .child(
            row()
                .key("ov-manage-bots")
                .role("button")
                .label(texts::OV_MANAGE.get(t.lang))
                .gap(5.0)
                .center_y()
                .cursor(Cursor::Pointer)
                .child(
                    text(texts::OV_MANAGE.get(t.lang))
                        .font(sans(11.5, 500.0, 15.0, 0.0))
                        .color(t.blue),
                )
                .child(icon(&icons::ARROW_RIGHT, 12.0).color(t.blue).a11y_hidden())
                .on_press(|s: &mut AppState| {
                    s.panel.bots.tasks_overview.open = false;
                    s.panel.bots.tab = super::PanelTab::Bots;
                }),
        );

    let card = modal(
        t,
        "tasks-overview-modal",
        texts::RECURRING_TASKS.get(t.lang),
    )
    .size(
        (win_w - 48.0).clamp(560.0, 720.0),
        (win_h - 80.0).clamp(480.0, 720.0),
    )
    .modal_tx(true, |s: &mut AppState, _| {
        s.panel.bots.tasks_overview.open = false;
    })
    .modal_scope(crate::app::BELOW_TOPBAR)
    .on_escape(|s: &mut AppState, _| {
        s.panel.bots.tasks_overview.open = false;
    })
    .child(
        col()
            .w_full()
            .h_full()
            .min_h(0.0)
            .padding(22.0)
            .gap(12.0)
            .child(modal_head(
                t,
                texts::RECURRING_TASKS.get(t.lang),
                texts::OV_SUB.get(t.lang),
                "ov-close",
                |s| {
                    s.panel.bots.tasks_overview.open = false;
                },
            ))
            .child(toolbar)
            .child(timeline)
            .child(footer),
    );

    Some(
        el().key("tasks-overview-scrim-layer")
            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .center()
            .child(modal_backdrop("tasks-overview-scrim"))
            .child(card),
    )
}

fn overview_row(s: &AppState, t: &Tokens, task: &ScheduledTask, divider: bool) -> El {
    let state = s.client.state();
    let time_str = format!("{}:{:02}", task.schedule.hour, task.schedule.minute);
    let cadence = texts::format_cadence_short(t.lang, &task.schedule);
    let (av_el, sub) = match &task.target {
        TaskTarget::Bot { bot_id } => match state.agents.bots().find(|b| b.id == *bot_id) {
            Some(bot) => (
                el().w(34.0)
                    .center_y()
                    .child(avatar::chief(&bot.bot_avatar(), 24.0)),
                format!("{} · #{}", bot.name, bot.folder),
            ),
            None => (el().w(34.0), bot_id.clone()),
        },
        TaskTarget::Group { group_id, .. } => {
            match state.agents.bot_groups().find(|g| g.id == *group_id) {
                Some(grp) => (
                    el().w(42.0)
                        .center_y()
                        .child(group_avatar_stack(s, t, grp, 18.0)),
                    format!(
                        "{} · {}",
                        grp.name,
                        texts::bots_count(t.lang, grp.members.len())
                    ),
                ),
                None => (el().w(34.0), group_id.clone()),
            }
        }
    };

    let hist_id = task.id.clone();
    let toggle_id = task.id.clone();
    let enabled = task.enabled;

    let mut r = row()
        .key(format!("ov-row-{}", task.id))
        .w_full()
        .py(8.0)
        .px(2.0)
        .gap(10.0)
        .center_y()
        .opacity(if enabled { 1.0 } else { 0.65 })
        .cursor(Cursor::Pointer)
        .on_press(move |s: &mut AppState| {
            s.panel.bots.tasks_overview.open = false;
            s.panel.bots.task_history = Some(hist_id.clone());
        })
        .child(
            el().w(48.0).shrink().child(
                text(time_str)
                    .font(sans(11.5, 400.0, 15.0, 0.0))
                    .color(t.text_2),
            ),
        )
        .child(av_el)
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(1.0)
                .child(
                    text(task.name.clone())
                        .font(sans(12.5, 600.0, 16.0, -0.005))
                        .color(t.text)
                        .truncate(),
                )
                .child(
                    text(sub)
                        .font(sans(11.0, 400.0, 14.0, 0.0))
                        .color(t.text_3)
                        .truncate(),
                ),
        )
        .child(
            text(cadence)
                .font(sans(11.5, 400.0, 15.0, 0.0))
                .color(t.text_3)
                .shrink(),
        )
        .child(
            switch(
                t,
                format!("ov-switch-{}", task.id),
                task.name.clone(),
                enabled,
            )
            .on_press(move |s: &mut AppState| {
                s.client
                    .send(Workspace::Agents(AgentCommand::SetScheduledTaskEnabled {
                        id: toggle_id.clone(),
                        enabled: !enabled,
                    }));
            }),
        );
    if divider {
        r = r
            .border_sides([1.0, 0.0, 0.0, 0.0], t.board.separator_border)
            .border_layout();
    }
    r
}

/* ============================================================
6. CONFIRM LEAVE GROUP MODAL (when bot has a role in the group)
============================================================ */

fn leave_group_confirm_modal(s: &AppState, cx: &Cx<AppState>, t: &Tokens) -> Option<El> {
    let pending = s.panel.bots.pending_leave.clone()?;
    let agents = &s.client.state().agents;
    let bot = agents.bots().find(|b| b.id == pending.bot_id)?;
    let group = agents.bot_groups().find(|g| g.id == pending.group_id)?;
    let roles = agents.bot_group_roles(&group.id, &bot.id);
    let dest_group_name = pending
        .target_group
        .as_deref()
        .and_then(|gid| agents.bot_groups().find(|g| g.id == gid))
        .map(|g| g.name.clone());

    let title = texts::leave_group_title(t.lang, &bot.name, &group.name);
    let mut impacts: Vec<String> = Vec::new();
    if roles.is_supervisor {
        impacts.push(texts::leave_group_supervisor_impact(
            t.lang,
            &bot.name,
            &group.name,
        ));
    }
    if !roles.assigned_tasks.is_empty() {
        impacts.push(texts::leave_group_tasks_impact(
            t.lang,
            &roles.assigned_tasks,
            &roles.sole_assignee_tasks,
        ));
    }
    if !roles.last_member_tasks.is_empty() {
        impacts.push(texts::leave_group_last_member_impact(
            t.lang,
            &bot.name,
            &group.name,
            &roles.last_member_tasks,
        ));
    }
    if let Some(dest) = &dest_group_name {
        impacts.push(texts::leave_group_move_impact(t.lang, &bot.name, dest));
    }

    let confirm_label = if pending.target_group.is_some() {
        texts::MOVE_BOT.get(t.lang)
    } else {
        texts::REMOVE_FROM_GROUP.get(t.lang)
    };
    let (win_w, _win_h) = cx.window_size();
    let confirm_pending = pending.clone();

    let impact_rows = impacts.into_iter().map(|line| {
        row()
            .w_full()
            .gap(8.0)
            .items_start()
            .child(
                el().size(5.0, 5.0)
                    .mt(6.0)
                    .radius(2.5)
                    .fill(t.amber)
                    .shrink()
                    .a11y_hidden(),
            )
            .child(
                text(line)
                    .font(sans(12.5, 400.0, 18.0, 0.0))
                    .color(t.text_2)
                    .wrap()
                    .grow(1.0)
                    .min_w(0.0),
            )
    });

    let footer = row()
        .w_full()
        .pt(8.0)
        .gap(8.0)
        .justify_end()
        .child(
            Button::new("bot-leave-cancel", texts::CANCEL.get(t.lang))
                .kind(ButtonKind::Secondary)
                .size(ButtonSize::Medium)
                .build(t)
                .on_press(|s: &mut AppState| {
                    s.panel.bots.pending_leave = None;
                }),
        )
        .child(
            Button::new("bot-leave-confirm", confirm_label)
                .kind(ButtonKind::Danger)
                .size(ButtonSize::Medium)
                .build(t)
                .on_press(move |s: &mut AppState| {
                    s.panel.bots.pending_leave = None;
                    super::panel::execute_leave_or_move(
                        s,
                        confirm_pending.bot_id.clone(),
                        confirm_pending.group_id.clone(),
                        confirm_pending.target_group.clone(),
                        confirm_pending.target_position,
                    );
                }),
        );

    let card = modal(t, "bot-leave-confirm-modal", title.clone())
        .w((win_w - 48.0).clamp(360.0, 460.0))
        .modal_tx(true, |s: &mut AppState, _| {
            s.panel.bots.pending_leave = None;
        })
        .modal_scope(crate::app::BELOW_TOPBAR)
        .on_escape(|s: &mut AppState, _| {
            s.panel.bots.pending_leave = None;
        })
        .child(
            col()
                .w_full()
                .padding(22.0)
                .gap(14.0)
                .child(modal_head(
                    t,
                    &title,
                    texts::LEAVE_GROUP_SUB.get(t.lang),
                    "bot-leave-close",
                    |s| {
                        s.panel.bots.pending_leave = None;
                    },
                ))
                .child(col().w_full().gap(8.0).children(impact_rows))
                .child(footer),
        );

    Some(
        el().key("bot-leave-confirm-wrap")
            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .center()
            .child(
                modal_backdrop("bot-leave-backdrop").on_press(|s: &mut AppState| {
                    s.panel.bots.pending_leave = None;
                }),
            )
            .child(card),
    )
}

/* ============================================================
7. CONFIRM DELETE BOT MODAL (triggered from sidebar context menu)
============================================================ */

fn delete_bot_confirm_modal(s: &AppState, cx: &Cx<AppState>, t: &Tokens) -> Option<El> {
    let bot_id = s.panel.bots.pending_delete_bot.clone()?;
    let bot = s.client.state().agents.bots().find(|b| b.id == bot_id)?;
    let title = texts::delete_bot_title(t.lang, &bot.name);
    let (win_w, _win_h) = cx.window_size();
    let del_id = bot.id.clone();

    let footer = row()
        .w_full()
        .pt(8.0)
        .gap(8.0)
        .justify_end()
        .child(
            Button::new("bot-delete-cancel", texts::CANCEL.get(t.lang))
                .kind(ButtonKind::Secondary)
                .size(ButtonSize::Medium)
                .build(t)
                .on_press(|s: &mut AppState| {
                    s.panel.bots.pending_delete_bot = None;
                }),
        )
        .child(
            Button::new("bot-delete-confirm", texts::DELETE_BOT.get(t.lang))
                .kind(ButtonKind::Danger)
                .size(ButtonSize::Medium)
                .leading_icon(&icons::DELETE)
                .build(t)
                .on_press(move |s: &mut AppState| {
                    s.panel.bots.pending_delete_bot = None;
                    if matches!(
                        &s.panel.bots.joined,
                        Some(super::JoinedSelection::Bot(id)) if id == &del_id
                    ) {
                        super::workspace::close_bot_modal(s);
                        s.panel.bots.close_joined();
                    }
                    s.client.send(Workspace::Agents(AgentCommand::RemoveBot {
                        id: del_id.clone(),
                    }));
                }),
        );

    let card = modal(t, "bot-delete-confirm-modal", title.clone())
        .w((win_w - 48.0).clamp(360.0, 440.0))
        .modal_tx(true, |s: &mut AppState, _| {
            s.panel.bots.pending_delete_bot = None;
        })
        .modal_scope(crate::app::BELOW_TOPBAR)
        .on_escape(|s: &mut AppState, _| {
            s.panel.bots.pending_delete_bot = None;
        })
        .child(
            col()
                .w_full()
                .padding(22.0)
                .gap(14.0)
                .child(modal_head(
                    t,
                    &title,
                    texts::DELETE_BOT_CONFIRM_SUB.get(t.lang),
                    "bot-delete-close",
                    |s| {
                        s.panel.bots.pending_delete_bot = None;
                    },
                ))
                .child(footer),
        );

    Some(
        el().key("bot-delete-confirm-wrap")
            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .center()
            .child(
                modal_backdrop("bot-delete-backdrop").on_press(|s: &mut AppState| {
                    s.panel.bots.pending_delete_bot = None;
                }),
            )
            .child(card),
    )
}
