use mh_protocol::Command;
use mh_protocol::agents::{BotListItem, Command as AgentCommand};

use super::super::bots::{BotGroupViewTab, BotViewTab, PanelTab, panel as bots_panel};
use super::super::testing::Harness;

#[test]
fn segmented_switch_toggles_bots_and_deployed_and_shows_nested_groups_and_next_tasks() {
    let mut ui = Harness::new(|_| ());
    assert_eq!(ui.state().panel.bots.tab, PanelTab::Deployed);
    assert!(ui.shows("panel-tab-bots"));
    assert!(ui.shows("panel-tab-deployed"));

    ui.click("panel-tab-bots");
    assert_eq!(ui.state().panel.bots.tab, PanelTab::Bots);
    // Grouped bots are nested under their groups, NEVER loose top-level rows!
    assert!(!ui.shows("bot-row-bot-sol"));
    assert!(!ui.shows("bot-row-bot-vera"));
    assert!(!ui.shows("bot-row-bot-mateo"));
    assert!(!ui.shows("bot-row-bot-luma"));
    assert!(ui.shows("group-bot-row-bot-group-growth-bot-sol"));
    assert!(ui.shows("group-bot-row-bot-group-growth-bot-vera"));
    assert!(ui.shows("group-bot-row-bot-group-growth-bot-mateo"));
    assert!(ui.shows("group-bot-row-bot-group-product-bot-luma"));
    // Loose bot (not in any group) appears at top level
    assert!(ui.shows("bot-row-bot-kira"));
    assert!(ui.shows("bot-group-row-bot-group-growth"));
    assert!(ui.shows("bot-group-row-bot-group-product"));
    assert!(ui.shows("bots-add-btn"));

    // Next scheduled task shows under bots that have one (bot task or group task), and NOT for bots without any
    assert!(ui.shows("group-bot-next-task-bot-group-growth-bot-sol"));
    assert!(ui.shows("group-bot-next-task-bot-group-growth-bot-vera"));
    assert!(ui.shows("group-bot-next-task-bot-group-product-bot-luma"));
    assert!(!ui.shows("bot-next-task-bot-kira"));

    // Collapsing a group hides its nested bots; expanding restores them
    ui.click("bot-group-toggle-bot-group-growth");
    assert!(!ui.shows("group-bot-row-bot-group-growth-bot-sol"));
    ui.click("bot-group-toggle-bot-group-growth");
    assert!(ui.shows("group-bot-row-bot-group-growth-bot-sol"));

    // Pressing icon-only + button opens Add Bot / Add Group menu
    ui.click("bots-add-btn");
    assert!(ui.shows("bots-add-menu"));
    assert!(ui.shows("bots-add-bot"));
    assert!(ui.shows("bots-add-group"));
    ui.click("bots-add-btn");
    assert!(!ui.shows("bots-add-menu"));

    // Pinning a loose bot and a group emits SetBotPinned / SetGroupPinned without opening the row
    ui.click("bot-pin-bot-kira");
    assert!(ui.state().panel.bots.joined.is_none());
    assert!(ui.sent().iter().any(|cmd| matches!(
        cmd,
        Command::Agents(AgentCommand::SetBotPinned { id, pinned: true }) if id == "bot-kira"
    )));
    ui.click("bot-group-pin-bot-group-product");
    assert!(ui.state().panel.bots.joined.is_none());
    assert!(ui.sent().iter().any(|cmd| matches!(
        cmd,
        Command::Agents(AgentCommand::SetGroupPinned { id, pinned: true }) if id == "bot-group-product"
    )));

    // Open Sol from nested group row -> Chat / Scheduled / Memory
    ui.click("group-bot-row-bot-group-growth-bot-sol");
    assert!(ui.shows("bot-joined-pane"));
    assert!(ui.shows("bot-head-provider"));
    assert!(ui.shows("agent-chat-composer"));
    assert!(ui.shows("agent-composer-add"));
    assert!(ui.shows("agent-composer-mic"));

    ui.click("bot-tab-scheduled");
    assert_eq!(ui.state().panel.bots.bot_tab, BotViewTab::Scheduled);
    assert!(ui.shows("bot-new-task"));

    // Open New Task modal
    ui.click("bot-new-task");
    assert!(ui.shows("task-editor-modal"));
    ui.click("task-ed-close");
    assert!(!ui.shows("task-editor-modal"));

    // Switch to Memory tab & add a memory
    ui.click("bot-tab-memory");
    assert_eq!(ui.state().panel.bots.bot_tab, BotViewTab::Memory);
    assert!(ui.shows("bot-mem-input"));
    ui.update(|s| {
        s.panel.bots.memory_input = rune::TextEdit::new("Always exclude QA signups");
    });
    ui.click("bot-mem-add");
    assert!(ui.sent().iter().any(|cmd| matches!(
        cmd,
        Command::Agents(AgentCommand::UpsertBotMemory { bot, text, .. })
            if bot == "bot-sol" && text == "Always exclude QA signups"
    )));
}

#[test]
fn bot_editor_reuses_avatar_creator_and_single_provider_picker() {
    let mut ui = Harness::new(|s| {
        s.panel.bots.tab = PanelTab::Bots;
        s.panel
            .bots
            .bot_editor
            .open_new("sonata", "anthropic", "claude-sonnet-4.5", "high");
    });
    assert!(ui.shows("bot-edit-modal"));
    assert!(ui.shows("bot-edit-provider"));
    assert!(ui.shows("bot-edit-name"));
    assert!(ui.shows("bot-edit-soul"));
    assert!(ui.shows("bot-edit-instructions"));
    assert!(ui.shows("bot-shape-flower"));

    ui.update(|s| {
        s.panel.bots.bot_editor.name = rune::TextEdit::new("Nova");
        s.panel.bots.bot_editor.role = rune::TextEdit::new("QA Lead");
    });
    ui.click("bot-edit-submit");
    assert!(!ui.shows("bot-edit-modal"));
    assert!(ui.sent().iter().any(|cmd| matches!(
        cmd,
        Command::Agents(AgentCommand::UpsertBot(input))
            if input.name == "Nova" && input.role == "QA Lead"
    )));
}

#[test]
fn bot_group_chat_omits_top_member_chips_and_keeps_mentions_tasks_and_overview() {
    let mut ui = Harness::new(|s| {
        s.panel.bots.tab = PanelTab::Bots;
        s.panel.bots.open_group("bot-group-growth".into());
    });
    assert!(ui.shows("bot-group-joined-pane"));
    // Member pills strip is removed from bot group chat
    assert!(!ui.shows("group-member-chip-bot-sol"));
    assert!(!ui.shows("group-member-chip-bot-vera"));
    assert!(ui.shows("group-composer-input"));
    assert!(ui.shows("group-composer-add"));
    assert!(ui.shows("group-composer-mic"));

    // Typing @ opens unified picker popover with group member bots
    ui.click("group-composer-input");
    ui.type_text("@");
    assert!(ui.shows("picker"));
    assert!(ui.shows("pick-mention-bot-sol"));
    ui.click("pick-mention-bot-sol");
    assert!(
        ui.state()
            .shell
            .group_composer("bot-group-growth")
            .text
            .contains("@Sol")
    );

    // Switch to Scheduled tab -> New task shows assignees selector
    ui.click("bot-group-tab-scheduled");
    assert_eq!(ui.state().panel.bots.group_tab, BotGroupViewTab::Scheduled);
    ui.click("bot-group-new-task");
    assert!(ui.shows("task-editor-modal"));
    assert!(ui.shows("task-assignee-everyone"));
    assert!(ui.shows("task-assignee-bot-sol"));
    ui.click("task-ed-close");

    // Open All Recurring Tasks overview & filter
    ui.click("bot-group-head-back");
    ui.update(|s| {
        s.panel.bots.tasks_overview.open = true;
    });
    assert!(ui.shows("tasks-overview-modal"));
    ui.click("ov-filter-groups");
    ui.click("ov-filter-bots");
    ui.click("ov-filter-all");
    ui.click("ov-close");
    assert!(!ui.shows("tasks-overview-modal"));
}

#[test]
fn leave_group_dialog_confirms_for_bot_with_role_and_skips_for_bot_without_role() {
    let mut ui = Harness::new(|s| {
        s.panel.bots.tab = PanelTab::Bots;
    });

    // Sol in Growth is Supervisor and has an assigned scheduled task -> dialog MUST open
    ui.update(|s| {
        bots_panel::request_leave_or_move(
            s,
            "bot-sol".into(),
            "bot-group-growth".into(),
            None,
            None,
        );
    });
    assert!(ui.shows("bot-leave-confirm-modal"));
    assert!(
        !ui.sent()
            .iter()
            .any(|c| matches!(c, Command::Agents(AgentCommand::RemoveBotFromGroup { .. }))),
        "must not leave before user confirms"
    );

    // Cancel keeps the bot in the group
    ui.click("bot-leave-cancel");
    assert!(!ui.shows("bot-leave-confirm-modal"));
    assert!(
        !ui.sent()
            .iter()
            .any(|c| matches!(c, Command::Agents(AgentCommand::RemoveBotFromGroup { .. }))),
        "cancel must not send RemoveBotFromGroup"
    );

    // Confirm executes RemoveBotFromGroup
    ui.update(|s| {
        bots_panel::request_leave_or_move(
            s,
            "bot-sol".into(),
            "bot-group-growth".into(),
            None,
            None,
        );
    });
    assert!(ui.shows("bot-leave-confirm-modal"));
    ui.click("bot-leave-confirm");
    assert!(!ui.shows("bot-leave-confirm-modal"));
    assert!(ui.sent().iter().any(|cmd| matches!(
        cmd,
        Command::Agents(AgentCommand::RemoveBotFromGroup { bot, group })
            if bot == "bot-sol" && group == "bot-group-growth"
    )));

    // Sol in Product has NO role (Luma is supervisor, no task assigned specifically to Sol) -> leaves immediately WITHOUT dialog!
    ui.update(|s| {
        bots_panel::request_leave_or_move(
            s,
            "bot-sol".into(),
            "bot-group-product".into(),
            None,
            None,
        );
    });
    assert!(!ui.shows("bot-leave-confirm-modal"));
    assert!(ui.sent().iter().any(|cmd| matches!(
        cmd,
        Command::Agents(AgentCommand::RemoveBotFromGroup { bot, group })
            if bot == "bot-sol" && group == "bot-group-product"
    )));
}

#[test]
fn reorder_helpers_respect_pinned_boundary_and_member_order() {
    let mut ui = Harness::new(|s| {
        s.panel.bots.tab = PanelTab::Bots;
    });

    // Unpinned items in demo: bot-group-product, bot-kira -> move bot-kira before bot-group-product
    ui.update(|s| {
        bots_panel::reorder_top_item(
            s,
            false,
            &BotListItem::Bot {
                id: "bot-kira".into(),
            },
            &BotListItem::Group {
                id: "bot-group-product".into(),
            },
            false,
        );
    });
    assert!(ui.sent().iter().any(|cmd| matches!(
        cmd,
        Command::Agents(AgentCommand::ReorderBots { pinned: false, items })
            if *items == vec![
                BotListItem::Bot { id: "bot-kira".into() },
                BotListItem::Group { id: "bot-group-product".into() },
            ]
    )));

    // Attempting to cross pinned/unpinned boundary emits nothing
    let before = ui.sent().len();
    ui.update(|s| {
        bots_panel::reorder_top_item(
            s,
            true,
            &BotListItem::Bot {
                id: "bot-kira".into(),
            },
            &BotListItem::Group {
                id: "bot-group-growth".into(),
            },
            false,
        );
    });
    assert_eq!(ui.sent().len(), before);

    // Reorder members inside bot-group-growth: move bot-mateo before bot-sol
    ui.update(|s| {
        bots_panel::reorder_group_member(s, "bot-group-growth", "bot-mateo", "bot-sol", false);
    });
    assert!(ui.sent().iter().any(|cmd| matches!(
        cmd,
        Command::Agents(AgentCommand::ReorderGroupMembers { group, members })
            if group == "bot-group-growth"
                && *members == vec!["bot-mateo".to_owned(), "bot-sol".to_owned(), "bot-vera".to_owned()]
    )));
}

fn rect_of(ui: &Harness, key: &str) -> [f32; 4] {
    ui.0.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
        .unwrap_or_else(|| panic!("{key} is not on screen"))
        .rect
}

#[test]
fn drag_nested_bot_onto_own_group_does_not_leave_while_drop_on_leave_zone_prompts() {
    let mut ui = Harness::new(|s| {
        s.panel.bots.tab = PanelTab::Bots;
    });
    let sol_rect = rect_of(&ui, "group-bot-row-bot-group-growth-bot-sol");
    let group_rect = rect_of(&ui, "bot-group-row-bot-group-growth");
    let sx = sol_rect[0] + sol_rect[2] * 0.5;
    let sy = sol_rect[1] + sol_rect[3] * 0.5;
    let gx = group_rect[0] + group_rect[2] * 0.5;
    let gy = group_rect[1] + group_rect[3] * 0.5;

    // Drag Sol onto its own group header -> must NOT leave or open confirmation dialog
    ui.0.pointer_down(sx, sy);
    ui.0.pointer_move(sx, sy - 10.0);
    ui.0.frame(0.5);
    ui.0.pointer_move(gx, gy);
    ui.0.frame(0.5);
    ui.0.pointer_up(gx, gy);
    ui.0.frame(1.0);
    assert!(!ui.shows("bot-leave-confirm-modal"));
    assert!(
        !ui.sent()
            .iter()
            .any(|c| matches!(c, Command::Agents(AgentCommand::RemoveBotFromGroup { .. })))
    );

    // Drag Sol onto the explicit leave drop zone -> opens confirmation dialog
    ui.0.pointer_down(sx, sy);
    ui.0.pointer_move(sx, sy + 14.0);
    ui.0.frame(0.5);
    assert!(ui.shows("bots-leave-drop-zone"));
    let zone = rect_of(&ui, "bots-leave-drop-zone");
    let zx = zone[0] + zone[2] * 0.5;
    let zy = zone[1] + zone[3] * 0.5;
    ui.0.pointer_move(zx, zy);
    ui.0.frame(0.5);
    ui.0.pointer_up(zx, zy);
    ui.0.frame(1.0);
    assert!(ui.shows("bot-leave-confirm-modal"));
}

#[test]
fn test_now_on_new_task_generates_id_and_runs_and_group_rules_save_clears_draft() {
    let mut ui = Harness::new(|s| {
        s.panel.bots.tab = PanelTab::Bots;
        s.panel.bots.open_group("bot-group-growth".into());
        s.panel.bots.group_tab = BotGroupViewTab::Rules;
    });
    ui.update(|s| {
        s.panel.bots.group_rules_draft = Some((
            "bot-group-growth".into(),
            rune::TextEdit::new("Short updates only."),
        ));
    });
    ui.click("bot-group-rules-save");
    assert!(ui.state().panel.bots.group_rules_draft.is_none());
    assert!(ui.sent().iter().any(|cmd| matches!(
        cmd,
        Command::Agents(AgentCommand::UpsertGroup {
            is_bot_group: true,
            rules: Some(r),
            ..
        }) if r == "Short updates only."
    )));

    // Unsaved task "Test now" sends UpsertScheduledTask(Some(id)) + RunScheduledTaskNow(id)
    ui.update(|s| {
        s.panel
            .bots
            .task_editor
            .open_new(mh_protocol::agents::TaskTarget::Bot {
                bot_id: "bot-sol".into(),
            });
        s.panel.bots.task_editor.name = rune::TextEdit::new("Quick check");
        s.panel.bots.task_editor.prompt = rune::TextEdit::new("Check KPIs");
    });
    ui.click("task-ed-test");
    let upserted_id = ui.sent().iter().find_map(|cmd| match cmd {
        Command::Agents(AgentCommand::UpsertScheduledTask(input))
            if input.name == "Quick check" =>
        {
            input.id.clone()
        }
        _ => None,
    });
    assert!(
        upserted_id.is_some(),
        "unsaved Test now must assign a task id"
    );
    let expected = upserted_id.unwrap();
    assert!(ui.sent().iter().any(|cmd| matches!(
        cmd,
        Command::Agents(AgentCommand::RunScheduledTaskNow { id }) if *id == expected
    )));
}

#[test]
fn monthly_task_editor_selects_multiple_days_including_30_31_and_matches_scheduler() {
    use mh_i18n::Lang;
    use mh_protocol::agents::{SchedulePreset, TaskSchedule, TaskTarget};

    let mut ui = Harness::new(|s| {
        s.panel.bots.tab = PanelTab::Bots;
        s.panel.bots.task_editor.open_new(TaskTarget::Bot {
            bot_id: "bot-sol".into(),
        });
        s.panel.bots.task_editor.name = rune::TextEdit::new("Payroll");
        s.panel.bots.task_editor.prompt = rune::TextEdit::new("Run payroll check");
    });

    // Switch to Monthly preset -> shows BoardUI DateCalendar with nav and 1..=31 days
    ui.click("task-preset-Monthly");
    assert!(ui.shows("task-monthly-calendar"));
    assert!(ui.shows("task-monthly-calendar-prev"));
    assert!(ui.shows("task-monthly-calendar-next"));
    assert!(ui.shows("task-dom-1"));
    assert!(ui.shows("task-dom-15"));
    assert!(ui.shows("task-dom-30"));
    assert!(ui.shows("task-dom-31"));

    // Navigate calendar forward into February (28 days) -> extra end-of-month pills 29, 30, 31 still shown
    ui.click("task-monthly-calendar-next"); // Jan 2027
    ui.click("task-monthly-calendar-next"); // Feb 2027 (28 days)
    assert_eq!(
        ui.state().panel.bots.task_editor.calendar_month,
        Some((2027, 2))
    );
    assert!(ui.shows("task-dom-28"));
    assert!(ui.shows("task-dom-29"));
    assert!(ui.shows("task-dom-30"));
    assert!(ui.shows("task-dom-31"));
    ui.click("task-monthly-calendar-prev");
    ui.click("task-monthly-calendar-prev");

    // Select days 15 and 30, deselect default day 1
    ui.click("task-dom-15");
    ui.click("task-dom-30");
    ui.click("task-dom-1");
    assert_eq!(
        ui.state().panel.bots.task_editor.schedule().days,
        vec![15, 30]
    );

    // Switching Monthly -> Custom resets days to valid weekday indices (0..=6)
    ui.click("task-preset-Custom");
    assert!(
        ui.state()
            .panel
            .bots
            .task_editor
            .schedule()
            .days
            .iter()
            .all(|&d| d <= 6)
    );

    // Back to Monthly, select 15 and 31, and save
    ui.click("task-preset-Monthly");
    ui.click("task-dom-15");
    ui.click("task-dom-31");
    ui.click("task-dom-1");
    ui.click("task-ed-submit");

    assert!(!ui.shows("task-editor-modal"));
    let saved = ui.sent().iter().find_map(|cmd| match cmd {
        Command::Agents(AgentCommand::UpsertScheduledTask(input)) if input.name == "Payroll" => {
            Some(input.schedule.clone())
        }
        _ => None,
    });
    let saved = saved.expect("expected UpsertScheduledTask for Payroll");
    assert_eq!(saved.preset, SchedulePreset::Monthly);
    assert_eq!(saved.days, vec![15, 31]);

    // Empty monthly days refused on submit
    ui.update(|s| {
        s.panel.bots.task_editor.open_new(TaskTarget::Bot {
            bot_id: "bot-sol".into(),
        });
        s.panel.bots.task_editor.name = rune::TextEdit::new("Empty monthly");
        s.panel.bots.task_editor.prompt = rune::TextEdit::new("Check");
        s.panel.bots.task_editor.preset = SchedulePreset::Monthly;
        s.panel.bots.task_editor.days.clear();
    });
    ui.click("task-ed-submit");
    assert!(ui.shows("task-editor-modal"));
    assert!(!ui.sent().iter().any(|cmd| matches!(
        cmd,
        Command::Agents(AgentCommand::UpsertScheduledTask(input))
            if input.name == "Empty monthly"
    )));

    // Schedule formatting and relative next run agree with scheduler for Feb end-of-month
    let feb_sched = TaskSchedule {
        preset: SchedulePreset::Monthly,
        days: vec![15, 30],
        hour: 9,
        minute: 0,
        interval_hours: None,
        window_start_hour: None,
        window_end_hour: None,
        timezone: "UTC".into(),
    };
    assert_eq!(
        super::super::bots::texts::format_schedule(Lang::En, &feb_sched),
        "Monthly · Days 15, 30 · 9:00"
    );
    assert_eq!(
        super::super::bots::texts::format_schedule(Lang::Es, &feb_sched),
        "Mensual · Días 15, 30 · 9:00"
    );
    // 2026-02-16 00:00:00 UTC = 1_771_200_000_000 -> next run is Feb 28 09:00 UTC (12 days ahead)
    let feb16 = 1_771_200_000_000;
    let next = feb_sched.next_run_at(feb16).unwrap();
    assert_eq!(
        super::super::bots::texts::format_relative_next(Lang::En, next, feb16, &feb_sched),
        "Feb 28 · 9:00"
    );
    assert_eq!(
        super::super::bots::texts::format_relative_next(Lang::Es, next, feb16, &feb_sched),
        "28 feb · 9:00"
    );

    // Editing an existing monthly task normalizes unsorted/duplicate days and re-clicking Monthly keeps them
    ui.update(|s| {
        let task = mh_protocol::agents::ScheduledTask {
            id: "task-edit-monthly".into(),
            name: "Billing".into(),
            prompt: "Run billing".into(),
            target: TaskTarget::Bot {
                bot_id: "bot-sol".into(),
            },
            agent_profile: None,
            schedule: TaskSchedule {
                preset: SchedulePreset::Monthly,
                days: vec![30, 15, 30],
                hour: 9,
                minute: 0,
                interval_hours: None,
                window_start_hour: None,
                window_end_hour: None,
                timezone: "CDMX".into(),
            },
            enabled: true,
            notify: true,
            next_run_at: None,
            last_run_at: None,
            runs: Vec::new(),
            created_at: 1,
            updated_at: 1,
        };
        s.panel.bots.task_editor.open_edit(&task);
    });
    assert_eq!(
        ui.state().panel.bots.task_editor.schedule().days,
        vec![15, 30]
    );
    ui.click("task-preset-Monthly");
    assert_eq!(
        ui.state().panel.bots.task_editor.schedule().days,
        vec![15, 30]
    );
}

#[test]
fn bot_chat_supports_attachments_voice_and_progress_indicator() {
    use crate::shell::attachments::{self, ComposerTarget};
    use crate::shell::recording::{self, RecordingTarget};
    use mh_protocol::agents::{PlanStep, PlanStepStatus, Status};
    use mh_protocol::chat::{ActivityKind, Attachment, AttachmentKind, ChiefActivity};

    let mut ui = Harness::new(|s| {
        s.panel.bots.tab = PanelTab::Bots;
        s.panel.bots.open_bot("bot-sol".into());
        s.edit_offline(|w| {
            let sol = w
                .agents
                .agents
                .iter_mut()
                .find(|a| a.id == "bot-sol")
                .unwrap();
            sol.status = Status::Running;
            sol.activity = Some(ChiefActivity {
                kind: ActivityKind::Thinking,
                target: None,
            });
            sol.plan = vec![
                PlanStep {
                    title: "Pull cohort metrics".into(),
                    status: PlanStepStatus::Completed,
                },
                PlanStep {
                    title: "Draft summary".into(),
                    status: PlanStepStatus::InProgress,
                },
                PlanStep {
                    title: "Post update".into(),
                    status: PlanStepStatus::Pending,
                },
            ];
            sol.messages.push(mh_protocol::agents::AgentMessage {
                id: "m-att".into(),
                sender: mh_protocol::agents::AgentMessageSender::Owner,
                text: "See attached".into(),
                at: 100,
                attachments: vec![Attachment {
                    id: "a-pdf".into(),
                    kind: AttachmentKind::File,
                    name: "report.pdf".into(),
                    mime: "application/pdf".into(),
                    size: 2048,
                    path: "/v1/chat/attachments/a-pdf.pdf".into(),
                }],
                error: None,
                reply_to: None,
                scheduled_run: None,
                agent_completion: None,
            });
            w.agents.agents.push(mh_protocol::agents::Agent {
                id: "sub-bot-sol-v1".into(),
                name: "Cohort QA".into(),
                folder: "sonata".into(),
                provider: "google".into(),
                model: None,
                effort: None,
                task: "Audit cohort SQL".into(),
                status: Status::Running,
                started_at: 1000,
                finished_at: None,
                progress: None,
                output: String::new(),
                answer: String::new(),
                approved: false,
                parent: Some("bot-sol".into()),
                avatar: mh_protocol::agents::AgentAvatar {
                    shape: "duna".into(),
                    color: "#7dd3fc".into(),

                    expression: None,
                },
                inspector: None,
                profile_id: None,
                group: None,
                activity: Some(ChiefActivity {
                    kind: ActivityKind::Searching,
                    target: Some("cohorts.sql".into()),
                }),
                plan: Vec::new(),
                archived: false,
                recovered: false,
                messages: Vec::new(),
                total_messages: 0,
                has_more_messages: false,
                bot: None,

                activity_rev: 0,
                thinking_count: 0,
                tool_count: 0,
            });
        });
    });

    // Bot chat stays minimal: working indicator shown, NO steps/subagents pills or tool/thinking clutter
    assert!(ui.shows("drawer-status-row"));
    assert!(!ui.shows("agent-composer-progress"));
    assert!(!ui.shows("agent-composer-subagents"));
    assert!(!ui.shows("agent-progress-popover"));
    assert!(!ui.shows("agent-composer-subagents"));
    assert!(!ui.shows("agent-subagents-popover"));

    // Attachment in message thread renders inline
    assert!(ui.shows("chat-pdf-a-pdf"));

    // Staging an attachment shows composer strip & sends without text
    let target = ComposerTarget::Agent("bot-sol".into());
    ui.update(|s| {
        attachments::stage_bytes_for(
            target.clone(),
            s,
            "chart.png".into(),
            "image/png".into(),
            vec![137, 80, 78, 71, 13, 10, 26, 10],
        );
    });
    assert!(ui.shows("composer-attachments"));
    ui.click("agent-composer-send");
    assert!(!ui.shows("composer-attachments"));
    assert!(ui.sent().iter().any(|cmd| matches!(
        cmd,
        Command::Agents(AgentCommand::SendMessage { agent, text, attachments, .. })
            if agent == "bot-sol" && text.is_empty() && attachments.len() == 1 && attachments[0].name == "chart.png"
    )));

    // Voice recording renders recording bar and sends RequestChangesAudio to the bot
    ui.0.update(|s, tx| {
        recording::start_with_target(
            RecordingTarget::Agent("bot-sol".into()),
            s,
            tx,
            |config, opened| {
                let (stream, writer) = rune::AudioInputStream::open_synthetic(config).unwrap();
                writer.push_sine(440.0, 0.5, 16_000);
                let _ = opened.send(Ok(stream));
            },
        );
    });
    ui.0.frame(0.1);
    assert!(ui.shows("rec-strip"));
    assert!(ui.shows("rec-send"));
    assert!(ui.shows("rec-cancel"));
    ui.click("rec-send");
    assert!(!ui.shows("rec-strip"));
    assert!(ui.sent().iter().any(|cmd| matches!(
        cmd,
        Command::Agents(AgentCommand::RequestChangesAudio { agent, gate: None, mime, data_b64, .. })
            if agent == "bot-sol" && mime == "audio/wav" && !data_b64.is_empty()
    )));
}

#[test]
fn bot_group_chat_supports_attachments_voice_and_progress_indicator() {
    use crate::shell::attachments::{self, ComposerTarget};
    use crate::shell::recording::{self, RecordingTarget};
    use mh_protocol::agents::{PlanStep, PlanStepStatus, Status};
    use mh_protocol::chat::{ActivityKind, Attachment, AttachmentKind, ChiefActivity};

    let mut ui = Harness::new(|s| {
        s.panel.bots.tab = PanelTab::Bots;
        s.panel.bots.open_group("bot-group-growth".into());
        s.edit_offline(|w| {
            let sol = w
                .agents
                .agents
                .iter_mut()
                .find(|a| a.id == "bot-sol")
                .unwrap();
            sol.status = Status::Running;
            sol.activity = Some(ChiefActivity {
                kind: ActivityKind::Thinking,
                target: None,
            });
            sol.plan = vec![
                PlanStep {
                    title: "Analyze funnel".into(),
                    status: PlanStepStatus::InProgress,
                },
                PlanStep {
                    title: "Share findings".into(),
                    status: PlanStepStatus::Pending,
                },
            ];
            let grp = w
                .agents
                .groups
                .iter_mut()
                .find(|g| g.id == "bot-group-growth")
                .unwrap();
            grp.messages.push(mh_protocol::agents::GroupMessage {
                id: "gm-att".into(),
                sender: mh_protocol::agents::GroupSender::Owner,
                text: "Review doc".into(),
                at: 100,
                attachments: vec![Attachment {
                    id: "g-pdf".into(),
                    kind: AttachmentKind::File,
                    name: "deck.pdf".into(),
                    mime: "application/pdf".into(),
                    size: 4096,
                    path: "/v1/chat/attachments/g-pdf.pdf".into(),
                }],
                error: None,
                reply_to: None,
                scheduled_run: None,
            });
        });
    });

    // Working indicator row shown for working bot in group without subagents or steps-left pills
    assert!(ui.shows("group-status-row-bot-sol"));
    assert!(!ui.shows("group-composer-progress-bot-sol"));
    assert!(!ui.shows("group-progress-popover-bot-sol"));
    assert!(!ui.shows("group-composer-subagents-bot-sol"));
    assert!(!ui.shows("group-subagents-popover-bot-sol"));

    // Attachment renders inline in bot group thread
    assert!(ui.shows("chat-pdf-g-pdf"));

    // Staging an attachment shows composer strip & sends without text
    let target = ComposerTarget::Group("bot-group-growth".into());
    ui.update(|s| {
        attachments::stage_bytes_for(
            target.clone(),
            s,
            "metrics.csv".into(),
            "text/csv".into(),
            b"day,users\n1,10\n".to_vec(),
        );
    });
    assert!(ui.shows("composer-attachments"));
    ui.click("group-composer-send");
    assert!(!ui.shows("composer-attachments"));
    assert!(ui.sent().iter().any(|cmd| matches!(
        cmd,
        Command::Agents(AgentCommand::SendGroupMessage { group, text, attachments, .. })
            if group == "bot-group-growth"
                && text.is_empty()
                && attachments.len() == 1
                && attachments[0].name == "metrics.csv"
    )));

    // Voice recording in bot group sends SendGroupAudio
    ui.0.update(|s, tx| {
        recording::start_with_target(
            RecordingTarget::Group("bot-group-growth".into()),
            s,
            tx,
            |config, opened| {
                let (stream, writer) = rune::AudioInputStream::open_synthetic(config).unwrap();
                writer.push_sine(440.0, 0.5, 16_000);
                let _ = opened.send(Ok(stream));
            },
        );
    });
    ui.0.frame(0.1);
    assert!(ui.shows("rec-strip"));
    ui.click("rec-send");
    assert!(!ui.shows("rec-strip"));
    assert!(ui.sent().iter().any(|cmd| matches!(
        cmd,
        Command::Agents(AgentCommand::SendGroupAudio { group, mime, data_b64, .. })
            if group == "bot-group-growth" && mime == "audio/wav" && !data_b64.is_empty()
    )));
}

#[test]
fn bot_working_visibility_and_failed_voice_restore_stay_scoped_to_visible_chat() {
    use crate::shell::{self, recording, working};
    use mh_protocol::agents::Status;

    let mut ui = Harness::new(|s| {
        s.frozen_now = None;
        s.visible = true;
        s.ready = true;
        s.edit_offline(|w| {
            for a in &mut w.agents.agents {
                a.status = Status::Done;
            }
            let sol = w
                .agents
                .agents
                .iter_mut()
                .find(|a| a.id == "bot-sol")
                .unwrap();
            sol.status = Status::Running;
        });
        s.panel.bots.tab = PanelTab::Bots;
        s.panel.bots.open_bot("bot-sol".into());
    });

    assert!(working::has_visible_working_agent(ui.state()));

    // Bots rail remains visible across bot sub-tabs while panel is open on Bots tab,
    // so the working spinner ring on the rail stays live; hiding the panel or switching
    // to Deployed (with no working deployed agents) stops ticks completely.
    ui.update(|s| s.panel.bots.bot_tab = BotViewTab::Scheduled);
    assert!(working::has_visible_working_agent(ui.state()));
    ui.update(|s| s.nav.panel_open = false);
    assert!(!working::has_visible_working_agent(ui.state()));
    ui.update(|s| {
        s.nav.panel_open = true;
        s.panel.bots.tab = PanelTab::Deployed;
    });
    assert!(!working::has_visible_working_agent(ui.state()));

    // Bot group keeps ticking while the Bots panel/group is visible, and stops when hidden
    ui.update(|s| {
        s.panel.bots.tab = PanelTab::Bots;
        s.panel.bots.open_group("bot-group-growth".into());
    });
    assert!(working::has_visible_working_agent(ui.state()));
    ui.update(|s| s.panel.bots.group_tab = BotGroupViewTab::Rules);
    assert!(working::has_visible_working_agent(ui.state()));
    ui.update(|s| s.nav.panel_open = false);
    assert!(!working::has_visible_working_agent(ui.state()));
    ui.update(|s| s.nav.panel_open = true);

    // Failed group voice command restores only when the group chat is visible
    let wav_b64 = recording::Recording::still(1).encoded().to_string();
    ui.0.update(|s, tx| {
        shell::restore(
            s,
            Command::Agents(AgentCommand::SendGroupAudio {
                group: "bot-group-growth".into(),
                mime: "audio/wav".into(),
                data_b64: wav_b64.clone(),
                reply_to: None,
            }),
        );
        recording::poll(s, tx);
    });
    ui.0.frame(0.1);
    assert!(
        !ui.shows("rec-strip"),
        "must not restore audio while Rules tab is open"
    );

    ui.0.update(|s, tx| {
        s.panel.bots.group_tab = BotGroupViewTab::Chat;
        recording::poll(s, tx);
    });
    ui.0.frame(0.1);
    assert!(
        ui.shows("rec-strip"),
        "must restore failed group voice recording once group Chat tab is visible"
    );
}

#[test]
fn pressing_or_focusing_chief_composer_keeps_bot_and_bot_group_chat_open() {
    use super::super::bots::JoinedSelection;
    use crate::shell::composer;
    use crate::theme::TOPBAR_H;
    use mh_protocol::chat::Command as ChatCommand;

    let mut ui = Harness::new(|s| {
        s.panel.bots.tab = PanelTab::Bots;
        s.panel.bots.open_bot("bot-sol".into());
    });
    assert!(ui.shows("bot-joined-pane"));
    assert_eq!(
        ui.state().panel.bots.joined,
        Some(JoinedSelection::Bot("bot-sol".into()))
    );

    // Programmatic focus on Chief composer keeps the bot chat open.
    ui.0.update(|_, tx| tx.focus(composer::COMPOSER, false));
    ui.0.frame(1.0);
    assert_eq!(
        ui.state().panel.bots.joined,
        Some(JoinedSelection::Bot("bot-sol".into()))
    );
    assert_eq!(ui.focused().as_deref(), Some(composer::COMPOSER));

    // Clicking Chief composer input keeps Sol's bot chat open and focuses the input.
    ui.click(composer::COMPOSER);
    assert!(ui.shows("bot-joined-pane"));
    assert_eq!(
        ui.state().panel.bots.joined,
        Some(JoinedSelection::Bot("bot-sol".into()))
    );
    assert_eq!(ui.focused().as_deref(), Some(composer::COMPOSER));

    // Typing, opening picker, and sending from Chief composer keeps Sol's bot chat open.
    ui.type_text("Ping Chief while reading Sol");
    ui.click(composer::COMPOSER_SEND);
    assert!(ui.shows("bot-joined-pane"));
    assert_eq!(
        ui.state().panel.bots.joined,
        Some(JoinedSelection::Bot("bot-sol".into()))
    );
    assert!(ui.sent().iter().any(|cmd| matches!(
        cmd,
        Command::Chat(ChatCommand::Send { text, .. }) if text == "Ping Chief while reading Sol"
    )));

    // Clicking non-interactive padding inside Chief's composer box keeps Sol open and keeps focus.
    let [cx, cy, cw, ch] = rect_of(&ui, composer::COMPOSER_BOX);
    ui.click_at(cx + cw * 0.5, cy + ch - 4.0);
    assert!(ui.shows("bot-joined-pane"));
    assert_eq!(ui.focused().as_deref(), Some(composer::COMPOSER));

    // Opening, interacting with, and closing Chief's provider picker keeps Sol open.
    ui.click(composer::PROVIDER_TRIGGER);
    assert!(ui.shows(composer::PROVIDER_MENU));
    assert!(ui.shows("bot-joined-pane"));
    ui.click(composer::MODEL_SEARCH);
    assert!(ui.shows(composer::PROVIDER_MENU));
    assert!(ui.shows("bot-joined-pane"));
    ui.click(composer::PROVIDER_TRIGGER);
    assert!(!ui.shows(composer::PROVIDER_MENU));
    assert!(ui.shows("bot-joined-pane"));
    ui.click(composer::COMPOSER);
    assert!(ui.shows("bot-joined-pane"));
    assert_eq!(ui.focused().as_deref(), Some(composer::COMPOSER));

    // Back button still closes Sol's bot chat cleanly.
    ui.click("bot-head-back");
    assert!(!ui.shows("bot-joined-pane"));
    assert_eq!(ui.state().panel.bots.joined, None);

    // Same guarantees for a bot group chat.
    ui.click("bot-group-row-bot-group-growth");
    assert!(ui.shows("bot-group-joined-pane"));
    assert_eq!(
        ui.state().panel.bots.joined,
        Some(JoinedSelection::BotGroup("bot-group-growth".into()))
    );
    ui.0.update(|_, tx| tx.focus(composer::COMPOSER, false));
    ui.0.frame(1.0);
    assert!(ui.shows("bot-group-joined-pane"));
    assert_eq!(ui.focused().as_deref(), Some(composer::COMPOSER));
    ui.click(composer::COMPOSER);
    assert!(ui.shows("bot-group-joined-pane"));
    assert_eq!(ui.focused().as_deref(), Some(composer::COMPOSER));
    ui.type_text("Message to Chief with group open");
    ui.click(composer::COMPOSER_SEND);
    assert!(ui.shows("bot-group-joined-pane"));
    assert_eq!(
        ui.state().panel.bots.joined,
        Some(JoinedSelection::BotGroup("bot-group-growth".into()))
    );
    let [gx, gy, gw, gh] = rect_of(&ui, composer::COMPOSER_BOX);
    ui.click_at(gx + gw * 0.5, gy + gh - 4.0);
    assert!(ui.shows("bot-group-joined-pane"));
    assert_eq!(ui.focused().as_deref(), Some(composer::COMPOSER));

    // Back button closes the bot group chat, and backdrop outside composer also dismisses it.
    ui.click("bot-group-head-back");
    assert!(!ui.shows("bot-group-joined-pane"));
    assert_eq!(ui.state().panel.bots.joined, None);

    ui.click("bot-group-row-bot-group-growth");
    assert!(ui.shows("bot-group-joined-pane"));
    ui.click_at(100.0, TOPBAR_H + 300.0);
    assert!(!ui.shows("bot-group-joined-pane"));
    assert_eq!(ui.state().panel.bots.joined, None);
}

#[test]
fn bot_group_and_supervisor_show_working_indicators_without_composer_pills() {
    use mh_protocol::agents::{Agent, AgentAvatar, PlanStep, PlanStepStatus, Status};
    use mh_protocol::chat::{ActivityKind, ChiefActivity};

    let mut ui = Harness::new(|s| {
        s.edit_offline(|w| {
            // Make Group Chief (bot-sol) actively working and omit it from group.members
            // to prove group chief activity is never dropped when omitted from members.
            if let Some(grp) = w
                .agents
                .groups
                .iter_mut()
                .find(|g| g.id == "bot-group-growth")
            {
                grp.chief = Some("bot-sol".into());
                grp.members.retain(|m| m != "bot-sol");
            }
            if let Some(sol) = w.agents.agents.iter_mut().find(|a| a.id == "bot-sol") {
                sol.status = Status::Running;
                sol.activity = Some(ChiefActivity {
                    kind: ActivityKind::Thinking,
                    target: Some("Coordinating weekly launch".into()),
                });
                sol.plan = vec![
                    PlanStep {
                        title: "Audit spend".into(),
                        status: PlanStepStatus::Completed,
                    },
                    PlanStep {
                        title: "Publish report".into(),
                        status: PlanStepStatus::InProgress,
                    },
                ];
            }
            // Add an active subagent under bot-sol
            w.agents.agents.push(Agent {
                id: "sub-growth-qa".into(),
                name: "Growth QA".into(),
                folder: "mango".into(),
                provider: "anthropic".into(),
                model: None,
                effort: None,
                task: "Verify funnel conversion numbers".into(),
                status: Status::Running,
                started_at: 1000,
                finished_at: None,
                progress: None,
                output: String::new(),
                answer: String::new(),
                approved: false,
                parent: Some("bot-sol".into()),
                avatar: AgentAvatar {
                    shape: "duna".into(),
                    color: "#7dd3fc".into(),
                    expression: None,
                },
                inspector: None,
                profile_id: None,
                group: None,
                activity: Some(ChiefActivity {
                    kind: ActivityKind::Searching,
                    target: Some("funnel.sql".into()),
                }),
                plan: Vec::new(),
                archived: false,
                recovered: false,
                messages: Vec::new(),
                total_messages: 0,
                has_more_messages: false,
                tool_count: 0,
                thinking_count: 0,
                activity_rev: 0,
                bot: None,
            });
        });
        s.panel.bots.tab = PanelTab::Bots;
    });

    // Group row in sidebar shows working activity line with Supervisor label and status dot (no ring)
    assert!(ui.shows("bot-group-working-bot-group-growth"));
    assert!(!ui.shows("bot-status-ring-bot-sol"));
    assert!(ui.0.elements().iter().any(|e| {
        e.role == "status"
            && e.label.as_deref() == Some("Bot working")
            && e.fill == ui.state().tokens().orange_spinner
    }));
    assert!(ui.shows("bot-status-dot-bot-group-growth-bot-sol"));
    assert!(!ui.shows("bot-status-ring-bot-sol"));
    assert!(ui.0.duplicate_keys().is_empty());
    let all_text: String =
        ui.0.elements()
            .iter()
            .filter_map(|e| e.text.as_deref())
            .collect::<Vec<_>>()
            .join(" ");
    assert!(all_text.contains("Supervisor"), "{all_text}");
    assert!(!all_text.contains("ACP"), "{all_text}");

    // Open group chat -> header and composer row show working status without subagents/steps pills
    ui.click("bot-group-row-bot-group-growth");
    assert!(ui.shows("bot-group-joined-pane"));
    assert!(ui.shows("bot-group-head-working-bot-group-growth"));
    assert!(ui.shows("group-status-row-bot-sol"));
    assert!(!ui.shows("group-composer-subagents-bot-sol"));
    assert!(!ui.shows("group-subagents-popover-bot-sol"));
    assert!(!ui.shows("group-composer-progress-bot-sol"));
    assert!(!ui.shows("group-progress-popover-bot-sol"));
}

#[test]
fn bot_chat_renders_agent_completion_notices_cleanly_in_en_and_es() {
    use mh_protocol::agents::{AgentCompletionNotice, AgentMessage, AgentMessageSender, RunStatus};

    for (lang, expected_done_sentence, expected_failed_sentence) in [
        ("en", "Task Nori is done", "Task Milo failed"),
        ("es", "La tarea Nori está lista", "La tarea Milo falló"),
    ] {
        let ui = Harness::new(|s| {
            s.nav.bots_v2 = true;
            s.panel.bots.tab = PanelTab::Bots;
            s.panel.bots.open_bot("bot-sol".into());
            s.edit_offline(|st| {
                st.settings.general.language = lang.into();
                let sol = st
                    .agents
                    .agents
                    .iter_mut()
                    .find(|a| a.id == "bot-sol")
                    .expect("sol bot exists");
                sol.messages.push(AgentMessage {
                    id: "ac-done".into(),
                    sender: AgentMessageSender::Chief,
                    text: String::new(),
                    at: 1000,
                    attachments: Vec::new(),
                    error: None,
                    reply_to: None,
                    scheduled_run: None,
                    agent_completion: Some(AgentCompletionNotice {
                        agent_id: "nori-1".into(),
                        agent_name: "Nori".into(),
                        folder: "sonata".into(),
                        task: "\n  Audit spend metrics\nSecond line".into(),
                        status: RunStatus::Done,
                        duration_ms: Some(42_000),
                        pr_number: Some(482),
                        pr_url: Some("https://github.com/org/sonata/pull/482".into()),
                        summary: "Metrics verified.".into(),
                        at: 1000,
                    }),
                });
                sol.messages.push(AgentMessage {
                    id: "ac-fail".into(),
                    sender: AgentMessageSender::Chief,
                    text: String::new(),
                    at: 2000,
                    attachments: Vec::new(),
                    error: None,
                    reply_to: None,
                    scheduled_run: None,
                    agent_completion: Some(AgentCompletionNotice {
                        agent_id: "milo-1".into(),
                        agent_name: "Milo".into(),
                        folder: "sonata".into(),
                        task: "Run migration".into(),
                        status: RunStatus::Failed,
                        duration_ms: Some(8_000),
                        pr_number: None,
                        pr_url: None,
                        summary: "Timeout".into(),
                        at: 2000,
                    }),
                });
                // Also verify loose sidebar bot row renders minimal completion sentence preview.
                if let Some(kira) = st.agents.agents.iter_mut().find(|a| a.id == "bot-kira") {
                    kira.messages.push(AgentMessage {
                        id: "ac-kira".into(),
                        sender: AgentMessageSender::Chief,
                        text: String::new(),
                        at: 2100,
                        attachments: Vec::new(),
                        error: None,
                        scheduled_run: None,
                        agent_completion: Some(AgentCompletionNotice {
                            agent_id: "milo-1".into(),
                            agent_name: "Milo".into(),
                            folder: "sonata".into(),
                            task: "Run migration".into(),
                            status: RunStatus::Failed,
                            duration_ms: Some(8_000),
                            pr_number: None,
                            pr_url: None,
                            summary: "Timeout".into(),
                            at: 2100,
                        }),
                        reply_to: None,
                    });
                }
            });
        });
        let elements = ui.0.elements();
        let all_text: String = elements
            .iter()
            .filter_map(|e| e.text.as_deref())
            .collect::<Vec<_>>()
            .join(" ");
        assert!(
            all_text.contains(expected_done_sentence),
            "{lang}: {all_text}"
        );
        assert!(
            all_text.contains(expected_failed_sentence),
            "{lang}: {all_text}"
        );
        let kira_preview = elements
            .iter()
            .find(|e| e.key.as_deref() == Some("bots-v2-row-preview-bot-kira"))
            .and_then(|e| e.text.as_deref());
        assert_eq!(
            kira_preview,
            Some(expected_failed_sentence),
            "sidebar preview should show minimal completion sentence ({lang})"
        );
        let listitem_labels: Vec<&str> = elements
            .iter()
            .filter(|e| e.role == "listitem")
            .filter_map(|e| e.label.as_deref())
            .collect();
        assert!(
            listitem_labels.contains(&expected_done_sentence),
            "{lang}: listitem labels {listitem_labels:?}"
        );
        assert!(
            listitem_labels.contains(&expected_failed_sentence),
            "{lang}: listitem labels {listitem_labels:?}"
        );
        for label in &listitem_labels {
            if label.contains("Nori") || label.contains("Milo") {
                for forbidden in [
                    "Agent finished",
                    "Agente terminado",
                    "#sonata",
                    "PR #482",
                    "42s",
                    "Completed",
                    "Completado",
                ] {
                    assert!(
                        !label.contains(forbidden),
                        "{lang}: unexpected metadata {forbidden:?} in notice label {label:?}"
                    );
                }
            }
        }
        for forbidden in [
            "Agent finished",
            "Agente terminado",
            "#sonata",
            "Audit spend metrics",
            "Run migration",
            "PR #482",
            "42s",
            "Milo · Failed",
            "Milo · Fallido",
            "Second line",
            "ACP",
        ] {
            assert!(
                !all_text.contains(forbidden),
                "{lang}: unexpected metadata {forbidden:?} in {all_text}"
            );
        }
    }
}

#[test]
fn agent_notice_sentence_covers_all_kinds_languages_and_empty_name_fallback() {
    use super::super::bots::texts::{
        AgentNoticeKind, agent_completion_display_name, agent_completion_sentence,
        agent_notice_sentence,
    };
    use mh_i18n::Lang;
    use mh_protocol::agents::{AgentCompletionNotice, RunStatus};

    assert_eq!(
        AgentNoticeKind::from(RunStatus::Done),
        AgentNoticeKind::Done
    );
    assert_eq!(
        AgentNoticeKind::from(RunStatus::Failed),
        AgentNoticeKind::Failed
    );
    assert_eq!(
        AgentNoticeKind::from(RunStatus::Running),
        AgentNoticeKind::Running
    );

    let cases = [
        (AgentNoticeKind::Done, Lang::En, "Nori", "Task Nori is done"),
        (AgentNoticeKind::Done, Lang::En, "", "Task is done"),
        (
            AgentNoticeKind::Done,
            Lang::Es,
            "Nori",
            "La tarea Nori está lista",
        ),
        (
            AgentNoticeKind::Done,
            Lang::Es,
            "   ",
            "La tarea está lista",
        ),
        (
            AgentNoticeKind::Failed,
            Lang::En,
            "Milo",
            "Task Milo failed",
        ),
        (AgentNoticeKind::Failed, Lang::En, "", "Task failed"),
        (
            AgentNoticeKind::Failed,
            Lang::Es,
            "Milo",
            "La tarea Milo falló",
        ),
        (AgentNoticeKind::Failed, Lang::Es, "", "La tarea falló"),
        (
            AgentNoticeKind::Running,
            Lang::En,
            "Koda",
            "Task Koda is running",
        ),
        (AgentNoticeKind::Running, Lang::En, "", "Task is running"),
        (
            AgentNoticeKind::Running,
            Lang::Es,
            "Koda",
            "La tarea Koda está en curso",
        ),
        (
            AgentNoticeKind::Running,
            Lang::Es,
            "",
            "La tarea está en curso",
        ),
        (
            AgentNoticeKind::Message,
            Lang::En,
            "Vera",
            "Task Vera sent a message",
        ),
        (
            AgentNoticeKind::Message,
            Lang::En,
            "",
            "Task sent a message",
        ),
        (
            AgentNoticeKind::Message,
            Lang::Es,
            "Vera",
            "La tarea Vera envió un mensaje",
        ),
        (
            AgentNoticeKind::Message,
            Lang::Es,
            "",
            "La tarea envió un mensaje",
        ),
    ];
    for (kind, lang, name, expected) in cases {
        assert_eq!(agent_notice_sentence(lang, kind, name), expected);
    }

    let task_line_notice = AgentCompletionNotice {
        agent_id: "a-1".into(),
        agent_name: "   ".into(),
        folder: "sonata".into(),
        task: "\n  Audit spend metrics  \nMore details".into(),
        status: RunStatus::Done,
        duration_ms: None,
        pr_number: None,
        pr_url: None,
        summary: String::new(),
        at: 1,
    };
    assert_eq!(
        agent_completion_display_name(&task_line_notice),
        "Audit spend metrics"
    );
    assert_eq!(
        agent_completion_sentence(Lang::En, &task_line_notice),
        "Task Audit spend metrics is done"
    );
    assert_eq!(
        agent_completion_sentence(Lang::Es, &task_line_notice),
        "La tarea Audit spend metrics está lista"
    );

    let empty_notice = AgentCompletionNotice {
        agent_name: String::new(),
        task: " \n\t ".into(),
        status: RunStatus::Failed,
        ..task_line_notice
    };
    assert_eq!(agent_completion_display_name(&empty_notice), "");
    assert_eq!(
        agent_completion_sentence(Lang::En, &empty_notice),
        "Task failed"
    );
    assert_eq!(
        agent_completion_sentence(Lang::Es, &empty_notice),
        "La tarea falló"
    );
}

#[test]
fn resolve_notice_fold_avatar_handles_live_task_avatar_profile_and_missing_agent() {
    use super::super::bots::pane::resolve_notice_fold_avatar;
    use crate::avatar;
    use mh_protocol::WorkspaceState;
    use mh_protocol::agents::{Agent, AgentAvatar, AgentCompletionNotice, RunStatus, Status};
    use mh_protocol::settings::{AgentProfile, Avatar};

    let mut state = WorkspaceState::default();
    state.settings.agents.push(AgentProfile {
        id: "prof-nori".into(),
        name: "Nori".into(),
        avatar: Avatar {
            expression: "happy".into(),
            shape: "heart".into(),
            color: "#f094d0".into(),
        },
        provider: "anthropic".into(),
        model: String::new(),
        effort: String::new(),
        instructions: String::new(),
        default_project: None,
    });

    // Live deployed agent with task-specific Fold avatar wins over profile name match.
    state.agents.agents.push(Agent {
        id: "nori-live".into(),
        name: "Nori".into(),
        folder: "sonata".into(),
        provider: "anthropic".into(),
        model: None,
        effort: None,
        task: "Check metrics".into(),
        status: Status::Done,
        started_at: 1,
        finished_at: Some(2),
        progress: None,
        output: String::new(),
        answer: String::new(),
        approved: false,
        parent: None,
        avatar: AgentAvatar {
            shape: "shield".into(),
            color: "#a3e0df".into(),
            expression: Some("focused".into()),
        },
        inspector: None,
        profile_id: Some("prof-nori".into()),
        group: None,
        activity: None,
        plan: Vec::new(),
        archived: false,
        recovered: false,
        messages: Vec::new(),
        total_messages: 0,
        has_more_messages: false,
        bot: None,
        activity_rev: 0,
        thinking_count: 0,
        tool_count: 0,
    });

    let base_notice = AgentCompletionNotice {
        agent_id: "nori-live".into(),
        agent_name: "Nori".into(),
        folder: "sonata".into(),
        task: "Check metrics".into(),
        status: RunStatus::Done,
        duration_ms: None,
        pr_number: None,
        pr_url: None,
        summary: String::new(),
        at: 2,
    };
    assert_eq!(
        resolve_notice_fold_avatar(&state, &base_notice),
        Avatar {
            shape: "shield".into(),
            color: "#a3e0df".into(),
            expression: "focused".into(),
        }
    );

    // Live deployed agent with non-Fold shape and no profile falls back to safe Fold avatar.
    state.agents.agents.push(Agent {
        id: "custom-live".into(),
        name: "Custom".into(),
        avatar: AgentAvatar {
            shape: "duna".into(),
            color: "   ".into(),
            expression: None,
        },
        profile_id: None,
        ..state.agents.agents[0].clone()
    });
    let custom_notice = AgentCompletionNotice {
        agent_id: "custom-live".into(),
        agent_name: "Custom".into(),
        ..base_notice.clone()
    };
    assert_eq!(
        resolve_notice_fold_avatar(&state, &custom_notice),
        Avatar {
            shape: "pocket".into(),
            expression: "neutral".into(),
            color: avatar::DEFAULT_HEX.into(),
        }
    );

    // Missing live agent falls back to case-insensitive profile name match.
    let profile_notice = AgentCompletionNotice {
        agent_id: "nori-gone".into(),
        agent_name: "  nOrI  ".into(),
        ..base_notice.clone()
    };
    assert_eq!(
        resolve_notice_fold_avatar(&state, &profile_notice),
        Avatar {
            expression: "happy".into(),
            shape: "heart".into(),
            color: "#f094d0".into(),
        }
    );

    // Missing live agent with no matching profile returns safe Fold fallback.
    let missing_notice = AgentCompletionNotice {
        agent_id: "ghost-1".into(),
        agent_name: "Ghost".into(),
        ..base_notice
    };
    assert_eq!(
        resolve_notice_fold_avatar(&state, &missing_notice),
        Avatar {
            expression: "neutral".into(),
            shape: "pocket".into(),
            color: avatar::DEFAULT_HEX.into(),
        }
    );
}

#[test]
fn bot_chat_renders_inline_video_player_and_handles_playback_controls_and_errors() {
    use mh_protocol::chat::{Attachment, AttachmentKind};

    let dir = tempfile::tempdir().unwrap();
    let clip_path = dir.path().join("bot-demo.mp4");
    // Minimal MP4 ftyp header so the file exists inside an allowed project folder.
    std::fs::write(
        &clip_path,
        b"\x00\x00\x00\x18ftypmp42\x00\x00\x00\x00mp42isom",
    )
    .unwrap();
    let clip_url = format!("file://{}", clip_path.display());

    let mut ui = Harness::new(|s| {
        s.edit_offline(|state| {
            state
                .settings
                .projects
                .push(mh_protocol::settings::Project {
                    id: "video-proj".into(),
                    name: "Video".into(),
                    path: dir.path().to_string_lossy().into(),
                    ..Default::default()
                });
            let sol = state
                .agents
                .agents
                .iter_mut()
                .find(|a| a.id == "bot-sol")
                .expect("bot-sol");
            sol.messages.push(mh_protocol::agents::AgentMessage {
                id: "m-bot-video".into(),
                sender: mh_protocol::agents::AgentMessageSender::Agent,
                text: format!("Recorded walkthrough:\n\n[bot-demo.mp4]({clip_url})"),
                at: 200,
                attachments: vec![Attachment {
                    id: "bot-vid-1.mp4".into(),
                    kind: AttachmentKind::Video,
                    name: "campaign-preview.mp4".into(),
                    mime: "video/mp4".into(),
                    size: 1_420_000,
                    path: "/v1/chat/attachments/bot-vid-1.mp4".into(),
                }],
                error: None,
                reply_to: None,
                scheduled_run: None,

                agent_completion: None,
            });
        });
        s.panel.bots.tab = PanelTab::Bots;
        s.panel.bots.open_bot("bot-sol".into());
    });

    // Both attachment video and inline file:// video render inside the bot chat.
    assert!(ui.shows("chat-video-bot-vid-1.mp4"));
    let file_video_key =
        ui.0.elements()
            .iter()
            .find_map(|e| {
                let k = e.key.as_deref()?;
                (k.starts_with("chat-file-video-")
                    && !k.ends_with("-poster")
                    && !k.ends_with("-expand"))
                .then(|| k.to_owned())
            })
            .expect("inline file:// video player in bot chat");

    // Clicking expand opens the video lightbox modal and starts playback cleanly.
    // Because the demo harness is offline, the lightbox immediately surfaces the
    // visible error state (Retry + Open externally) rather than a silent blank box.
    ui.click("chat-video-bot-vid-1.mp4-expand");
    assert!(ui.shows("attachment-lightbox"));
    assert!(ui.shows("lightbox-preview"));
    assert!(ui.shows("lightbox-preview-retry"));
    assert!(ui.shows("lightbox-preview-open-ext"));
    ui.click("lightbox-close");
    assert!(!ui.shows("attachment-lightbox"));

    // After closing the lightbox, the inline video card reflects the same visible
    // error state and Retry stays responsive.
    assert!(ui.shows("chat-video-bot-vid-1.mp4-retry"));
    assert!(ui.shows("chat-video-bot-vid-1.mp4-open-ext"));
    ui.click("chat-video-bot-vid-1.mp4-retry");
    assert!(ui.shows("chat-video-bot-vid-1.mp4-retry"));

    // Clicking play on the local file:// video attempts native inline playback directly
    // (building a real Player, which surfaces decode error cleanly on stub bytes instead of a
    // silent black box).
    ui.click(&format!("{file_video_key}-poster"));
    let active_or_failed = ui.shows(&format!("{file_video_key}-controls"))
        || ui.shows(&format!("{file_video_key}-retry"));
    assert!(
        active_or_failed,
        "clicking play on bot file:// video must mount player controls or visible error state"
    );
}

fn hover_key(ui: &mut Harness, key: &str) {
    let (x, y) = ui.0.find(key).unwrap_or_else(|| panic!("{key}"));
    ui.0.pointer_move(x, y);
    ui.0.frame(1.0);
    ui.0.settle_all();
    ui.0.frame(1.0);
}

#[test]
fn bot_chat_reply_strip_escape_send_quote_and_localization() {
    use mh_protocol::agents::{AgentMessage, AgentMessageSender};

    let mut ui = Harness::new(|s| {
        s.nav.bots_v2 = true;
        s.panel.bots.tab = PanelTab::Bots;
        s.panel.bots.open_bot("bot-sol".into());
        s.edit_offline(|w| {
            let sol = w
                .agents
                .agents
                .iter_mut()
                .find(|a| a.id == "bot-sol")
                .unwrap();
            sol.messages.push(AgentMessage {
                id: "sol-1".into(),
                sender: AgentMessageSender::Agent,
                text: "**Weekly** CPA recap".into(),
                at: 100,
                attachments: Vec::new(),
                error: None,
                reply_to: None,
                scheduled_run: None,
                agent_completion: None,
            });
            sol.messages.push(AgentMessage {
                id: "own-1".into(),
                sender: AgentMessageSender::Owner,
                text: "Keep watching ROAS".into(),
                at: 200,
                attachments: Vec::new(),
                error: None,
                reply_to: None,
                scheduled_run: None,
                agent_completion: None,
            });
        });
    });

    // Click Reply on bot message -> shows strip with stripped snippet, focuses composer
    hover_key(&mut ui, "agent-msg-sol-1");
    ui.click("agent-msg-sol-1-reply");
    assert!(ui.shows("agent-reply-strip"));
    assert_eq!(ui.focused().as_deref(), Some("agent-chat-composer"));
    let labels = ui.labels();
    assert!(labels.contains("Cancel reply"), "{labels}");
    let text =
        ui.0.elements()
            .iter()
            .filter_map(|e| e.text.as_deref())
            .collect::<Vec<_>>()
            .join(" ");
    assert!(text.contains("Replying to Sol"), "{text}");
    assert!(text.contains("Weekly CPA recap"), "{text}");

    // Spanish localization for bot message reply
    ui.update(|s| s.edit_offline(|w| w.settings.general.language = "es".into()));
    let es_labels = ui.labels();
    assert!(es_labels.contains("Cancelar respuesta"), "{es_labels}");
    let es_text =
        ui.0.elements()
            .iter()
            .filter_map(|e| e.text.as_deref())
            .collect::<Vec<_>>()
            .join(" ");
    assert!(es_text.contains("Respondiendo a Sol"), "{es_text}");

    // Switch back to EN, close button clears strip and keeps composer focused
    ui.update(|s| s.edit_offline(|w| w.settings.general.language = "en".into()));
    ui.click("agent-reply-close");
    assert!(!ui.shows("agent-reply-strip"));
    assert_eq!(ui.focused().as_deref(), Some("agent-chat-composer"));

    // Reply to own message renders "Replying to yourself" / "Respondiendo a ti"
    hover_key(&mut ui, "agent-msg-own-1");
    ui.click("agent-msg-own-1-reply");
    let own_text =
        ui.0.elements()
            .iter()
            .filter_map(|e| e.text.as_deref())
            .collect::<Vec<_>>()
            .join(" ");
    assert!(own_text.contains("Replying to yourself"), "{own_text}");
    ui.update(|s| s.edit_offline(|w| w.settings.general.language = "es".into()));
    let own_es =
        ui.0.elements()
            .iter()
            .filter_map(|e| e.text.as_deref())
            .collect::<Vec<_>>()
            .join(" ");
    assert!(own_es.contains("Respondiendo a ti"), "{own_es}");
    ui.update(|s| s.edit_offline(|w| w.settings.general.language = "en".into()));

    // Escape clears reply strip while keeping bots-v2 chat open (both inside & outside composer)
    ui.escape();
    assert!(!ui.shows("agent-reply-strip"));
    assert!(ui.shows("bots-v2-main"));
    hover_key(&mut ui, "agent-msg-own-1");
    ui.click("agent-msg-own-1-reply");
    assert!(ui.shows("agent-reply-strip"));
    ui.0.update(|_, tx| tx.focus("agent-msg-own-1", false));
    ui.0.frame(1.0);
    ui.escape();
    assert!(!ui.shows("agent-reply-strip"));
    assert!(ui.shows("bots-v2-main"));

    // Send reply with reply_to, verify strip clears and quote renders on persisted reply
    hover_key(&mut ui, "agent-msg-sol-1");
    ui.click("agent-msg-sol-1-reply");
    ui.click("agent-chat-composer");
    ui.type_text("Sending reply");
    ui.click("agent-composer-send");
    assert!(!ui.shows("agent-reply-strip"));
    assert!(ui.sent().iter().any(|cmd| matches!(
        cmd,
        Command::Agents(AgentCommand::SendMessage { agent, text, reply_to, .. })
            if agent == "bot-sol" && text == "Sending reply" && reply_to.as_deref() == Some("sol-1")
    )));

    ui.update(|s| {
        s.edit_offline(|w| {
            let sol = w
                .agents
                .agents
                .iter_mut()
                .find(|a| a.id == "bot-sol")
                .unwrap();
            sol.messages.push(AgentMessage {
                id: "own-2".into(),
                sender: AgentMessageSender::Owner,
                text: "Sending reply".into(),
                at: 300,
                attachments: Vec::new(),
                error: None,
                reply_to: Some("sol-1".into()),
                scheduled_run: None,
                agent_completion: None,
            });
        });
    });
    assert!(ui.shows("agent-msg-own-2-reply-quote"));
}

#[test]
fn bot_group_chat_reply_strip_escape_send_voice_and_quote() {
    use crate::shell::{
        self,
        group_chat::GROUP_COMPOSER,
        recording::{self, RecordingTarget},
    };
    use mh_protocol::agents::{GroupMessage, GroupSender};

    let mut ui = Harness::new(|s| {
        s.nav.bots_v2 = true;
        s.panel.bots.tab = PanelTab::Bots;
        s.panel.bots.open_group("bot-group-growth".into());
        s.edit_offline(|w| {
            let grp = w
                .agents
                .groups
                .iter_mut()
                .find(|g| g.id == "bot-group-growth")
                .unwrap();
            grp.messages.push(GroupMessage {
                id: "gm-sol".into(),
                sender: GroupSender::Agent {
                    id: "bot-sol".into(),
                    name: "Sol".into(),
                    folder: "sonata".into(),
                    avatar: mh_protocol::agents::AgentAvatar {
                        shape: "star".into(),
                        color: "#f29191".into(),
                        expression: None,
                    },
                },
                text: "**Funnel** looks strong".into(),
                at: 100,
                attachments: Vec::new(),
                error: None,
                reply_to: None,
                scheduled_run: None,
            });
            grp.messages.push(GroupMessage {
                id: "gm-own".into(),
                sender: GroupSender::Owner,
                text: "Let's scale budget".into(),
                at: 200,
                attachments: Vec::new(),
                error: None,
                reply_to: None,
                scheduled_run: None,
            });
        });
    });

    // Clicking Reply shows strip with sender & snippet and focuses GROUP_COMPOSER
    hover_key(&mut ui, "group-msg-gm-sol");
    ui.click("group-msg-gm-sol-reply");
    assert!(ui.shows("group-reply-strip"));
    assert_eq!(ui.focused().as_deref(), Some(GROUP_COMPOSER));
    let labels = ui.labels();
    assert!(labels.contains("Cancel reply"), "{labels}");
    let text =
        ui.0.elements()
            .iter()
            .filter_map(|e| e.text.as_deref())
            .collect::<Vec<_>>()
            .join(" ");
    assert!(text.contains("Replying to Sol"), "{text}");
    assert!(text.contains("Funnel looks strong"), "{text}");

    // Spanish labels on group reply strip
    ui.update(|s| s.edit_offline(|w| w.settings.general.language = "es".into()));
    assert!(ui.labels().contains("Cancelar respuesta"));
    let es_text =
        ui.0.elements()
            .iter()
            .filter_map(|e| e.text.as_deref())
            .collect::<Vec<_>>()
            .join(" ");
    assert!(es_text.contains("Respondiendo a Sol"), "{es_text}");
    ui.update(|s| s.edit_offline(|w| w.settings.general.language = "en".into()));

    // Escape cancels group reply without closing bots-v2-main
    ui.escape();
    assert!(!ui.shows("group-reply-strip"));
    assert!(ui.shows("bots-v2-main"));

    // Replying to Owner shows "Replying to yourself" / "Respondiendo a ti" and close clears it
    hover_key(&mut ui, "group-msg-gm-own");
    ui.click("group-msg-gm-own-reply");
    let own_text =
        ui.0.elements()
            .iter()
            .filter_map(|e| e.text.as_deref())
            .collect::<Vec<_>>()
            .join(" ");
    assert!(own_text.contains("Replying to yourself"), "{own_text}");
    ui.update(|s| s.edit_offline(|w| w.settings.general.language = "es".into()));
    let own_es =
        ui.0.elements()
            .iter()
            .filter_map(|e| e.text.as_deref())
            .collect::<Vec<_>>()
            .join(" ");
    assert!(own_es.contains("Respondiendo a ti"), "{own_es}");
    ui.update(|s| s.edit_offline(|w| w.settings.general.language = "en".into()));
    ui.click("group-reply-close");
    assert!(!ui.shows("group-reply-strip"));
    assert_eq!(ui.focused().as_deref(), Some(GROUP_COMPOSER));

    // Sending text reply includes reply_to in SendGroupMessage and clears strip
    hover_key(&mut ui, "group-msg-gm-sol");
    ui.click("group-msg-gm-sol-reply");
    ui.click(GROUP_COMPOSER);
    ui.type_text("Ship it");
    ui.click("group-composer-send");
    assert!(!ui.shows("group-reply-strip"));
    let group_cmd = ui
        .sent()
        .iter()
        .find(|c| matches!(c, Command::Agents(AgentCommand::SendGroupMessage { .. })))
        .cloned()
        .expect("SendGroupMessage sent");
    assert_eq!(
        group_cmd,
        Command::Agents(AgentCommand::SendGroupMessage {
            group: "bot-group-growth".into(),
            text: "Ship it".into(),
            attachments: Vec::new(),
            reply_to: Some("gm-sol".into()),
        })
    );

    // Failed SendGroupMessage restores reply_to
    ui.0.update(|s, _| shell::restore(s, group_cmd));
    ui.0.frame(1.0);
    assert!(ui.shows("group-reply-strip"));
    assert_eq!(
        ui.state()
            .shell
            .group_reply("bot-group-growth")
            .map(String::as_str),
        Some("gm-sol")
    );

    // Voice recording keeps group-reply-strip visible and sends reply_to in SendGroupAudio
    ui.0.update(|s, tx| {
        recording::start_with_target(
            RecordingTarget::Group("bot-group-growth".into()),
            s,
            tx,
            |config, opened| {
                let (stream, writer) = rune::AudioInputStream::open_synthetic(config).unwrap();
                writer.push_sine(440.0, 0.5, 16_000);
                let _ = opened.send(Ok(stream));
            },
        );
    });
    ui.0.frame(0.1);
    assert!(ui.shows("rec-strip"));
    assert!(ui.shows("group-reply-strip"));
    ui.click("rec-send");
    assert!(!ui.shows("group-reply-strip"));
    let audio_cmd = ui
        .sent()
        .iter()
        .find(|c| matches!(c, Command::Agents(AgentCommand::SendGroupAudio { .. })))
        .cloned()
        .expect("SendGroupAudio sent");
    assert!(matches!(
        &audio_cmd,
        Command::Agents(AgentCommand::SendGroupAudio {
            group,
            reply_to,
            ..
        }) if group == "bot-group-growth" && reply_to.as_deref() == Some("gm-sol")
    ));

    // Persisted group message with reply_to renders quote above bubble, and hides if deleted
    ui.update(|s| {
        s.edit_offline(|w| {
            let grp = w
                .agents
                .groups
                .iter_mut()
                .find(|g| g.id == "bot-group-growth")
                .unwrap();
            grp.messages.push(GroupMessage {
                id: "gm-reply".into(),
                sender: GroupSender::Owner,
                text: "Ship it".into(),
                at: 300,
                attachments: Vec::new(),
                error: None,
                reply_to: Some("gm-sol".into()),
                scheduled_run: None,
            });
        });
    });
    assert!(ui.shows("group-msg-gm-reply-reply-quote"));

    // Restore failed SendGroupAudio and verify deleted target hides strip and quote gracefully
    ui.0.update(|s, _| shell::restore(s, audio_cmd));
    ui.0.frame(1.0);
    assert_eq!(
        ui.state()
            .shell
            .group_reply("bot-group-growth")
            .map(String::as_str),
        Some("gm-sol")
    );
    ui.update(|s| {
        s.edit_offline(|w| {
            let grp = w
                .agents
                .groups
                .iter_mut()
                .find(|g| g.id == "bot-group-growth")
                .unwrap();
            grp.messages.retain(|m| m.id != "gm-sol");
        });
    });
    assert!(!ui.shows("group-reply-strip"));
    assert!(!ui.shows("group-msg-gm-reply-reply-quote"));
}

#[test]
fn bot_editor_and_composer_adapt_per_model_efforts_and_clear_incompatible() {
    // 1. Bot editor modal adapts per-model efforts, clears incompatible effort, and omits badge on avatar preview.
    let mut ui = Harness::new(|s| {
        crate::shell::scenes::opencode_issue_219_state(s, "opencode/hy4-flash-free", "none");
        s.nav.bots_v2 = false;
        s.panel.bots.tab = PanelTab::Bots;
        s.panel
            .bots
            .bot_editor
            .open_new("opencode", "opencode/hy4-flash-free", "none", "sonata");
    });
    ui.click("bot-edit-provider");
    ui.0.settle_all();
    ui.0.frame(0.016);
    assert!(ui.shows("bot-edit-effort-none"));
    assert!(ui.shows("bot-edit-effort-high"));
    assert!(!ui.shows("bot-edit-effort-low"));

    ui.click("bot-edit-model-opencode-deepseek-v4.1-flash-free");
    assert_eq!(ui.state().panel.bots.bot_editor.effort, "");
    assert!(ui.shows("bot-edit-effort-low"));
    assert!(ui.shows("bot-edit-effort-high"));
    assert!(ui.shows("bot-edit-effort-max"));
    assert!(!ui.shows("bot-edit-effort-none"));

    ui.click("bot-edit-effort-high");
    assert_eq!(ui.state().panel.bots.bot_editor.effort, "high");

    ui.click("bot-edit-model-search");
    ui.type_text("big-pickle");
    ui.click("bot-edit-model-opencode-big-pickle");
    assert_eq!(ui.state().panel.bots.bot_editor.effort, "");
    assert!(!ui.shows("bot-edit-effort-track"));
    let elements = ui.0.elements();
    let trigger_label = elements
        .iter()
        .find(|e| e.key.as_deref() == Some("bot-edit-provider"))
        .and_then(|e| e.label.clone())
        .unwrap_or_default();
    assert!(
        !trigger_label.contains('·'),
        "bot editor trigger must omit effort on no-effort model: {trigger_label}"
    );
    let picker_rect = elements
        .iter()
        .find(|e| e.key.as_deref() == Some("bot-picker"))
        .expect("bot avatar picker")
        .rect;
    let avatar_texts: Vec<String> = elements
        .into_iter()
        .filter(|e| {
            !e.exiting
                && e.rect[0] >= picker_rect[0] - 1.0
                && e.rect[1] >= picker_rect[1] - 1.0
                && e.rect[0] + e.rect[2] <= picker_rect[0] + picker_rect[2] + 1.0
                && e.rect[1] + e.rect[3] <= picker_rect[1] + picker_rect[3] + 1.0
        })
        .filter_map(|e| e.text)
        .collect();
    assert!(
        !avatar_texts.iter().any(|txt| txt.contains("Big Pickle ·")),
        "avatar creator preview must not display effort on no-effort model: {avatar_texts:?}"
    );

    // 2. Bots v2 composer adapts efforts and clears incompatible effort via SetBotProvider.
    let mut chat_ui = Harness::new(|s| {
        crate::shell::scenes::opencode_issue_219_state(s, "opencode/hy4-flash-free", "none");
        s.nav.bots_v2 = true;
        let mut target_id = None;
        s.edit_offline(|state| {
            if let Some(bot) = state.agents.agents.iter_mut().find(|a| a.is_bot()) {
                bot.provider = "opencode".into();
                bot.model = Some("opencode/hy4-flash-free".into());
                bot.effort = Some("none".into());
                target_id = Some(bot.id.clone());
            }
        });
        if let Some(id) = target_id {
            s.panel.bots.open_bot(id);
        }
        s.panel.open_provider_picker();
    });
    chat_ui.0.settle_all();
    chat_ui.0.frame(0.016);
    assert!(chat_ui.shows("agent-composer-effort-none"));
    assert!(chat_ui.shows("agent-composer-effort-high"));
    assert!(!chat_ui.shows("agent-composer-effort-low"));

    chat_ui.click("agent-composer-model-opencode-deepseek-v4.1-flash-free");
    assert!(chat_ui.sent().iter().any(|cmd| matches!(
        cmd,
        Command::Agents(AgentCommand::SetBotProvider { model, effort, .. })
            if model.as_deref() == Some("opencode/deepseek-v4.1-flash-free") && effort.is_none()
    )));
    assert!(chat_ui.shows("agent-composer-effort-low"));
    assert!(chat_ui.shows("agent-composer-effort-high"));
    assert!(chat_ui.shows("agent-composer-effort-max"));
    assert!(!chat_ui.shows("agent-composer-effort-none"));

    chat_ui.click("agent-composer-effort-high");
    chat_ui.click("agent-composer-model-search");
    chat_ui.type_text("big-pickle");
    chat_ui.click("agent-composer-model-opencode-big-pickle");
    assert!(!chat_ui.shows("agent-composer-effort-track"));
    assert!(chat_ui.sent().iter().rev().any(|cmd| matches!(
        cmd,
        Command::Agents(AgentCommand::SetBotProvider { model, effort, .. })
            if model.as_deref() == Some("opencode/big-pickle") && effort.is_none()
    )));
}
