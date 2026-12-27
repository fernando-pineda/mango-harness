use mh_protocol::Command;
use mh_protocol::agents::Command as AgentCommand;

use super::super::bots::{BotGroupViewTab, BotViewTab, PanelTab};
use super::super::testing::Harness;

#[test]
fn segmented_switch_toggles_bots_and_deployed_and_opens_bot_tabs() {
    let mut ui = Harness::new(|_| ());
    assert_eq!(ui.state().panel.bots.tab, PanelTab::Deployed);
    assert!(ui.shows("panel-tab-bots"));
    assert!(ui.shows("panel-tab-deployed"));

    ui.click("panel-tab-bots");
    assert_eq!(ui.state().panel.bots.tab, PanelTab::Bots);
    assert!(ui.shows("bot-row-bot-sol"));
    assert!(ui.shows("bot-group-row-bot-group-growth"));
    assert!(ui.shows("bots-add-btn"));
    assert!(!ui.shows("bots-groups-head"));
    assert!(!ui.shows("bots-section-head"));
    assert!(!ui.shows("bots-panel-footer"));

    // Pressing icon-only + button opens Add Bot / Add Group menu
    ui.click("bots-add-btn");
    assert!(ui.shows("bots-add-menu"));
    assert!(ui.shows("bots-add-bot"));
    assert!(ui.shows("bots-add-group"));
    ui.click("bots-add-btn");
    assert!(!ui.shows("bots-add-menu"));

    // Pinning a bot and a group emits SetBotPinned / SetGroupPinned without opening the row
    ui.click("bot-pin-bot-vera");
    assert!(ui.state().panel.bots.joined.is_none());
    assert!(ui.sent().iter().any(|cmd| matches!(
        cmd,
        Command::Agents(AgentCommand::SetBotPinned { id, pinned: true }) if id == "bot-vera"
    )));
    ui.click("bot-group-pin-bot-group-product");
    assert!(ui.state().panel.bots.joined.is_none());
    assert!(ui.sent().iter().any(|cmd| matches!(
        cmd,
        Command::Agents(AgentCommand::SetGroupPinned { id, pinned: true }) if id == "bot-group-product"
    )));

    // Open Sol -> Chat / Scheduled / Memory
    ui.click("bot-row-bot-sol");
    assert!(ui.shows("bot-joined-pane"));
    assert!(ui.shows("bot-head-provider"));
    assert!(ui.shows("bot-chat-composer"));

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
    // Avatar creator shape/color controls from chief::avatar_creator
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
fn bot_group_chat_mentions_tasks_and_overview_work() {
    let mut ui = Harness::new(|s| {
        s.panel.bots.tab = PanelTab::Bots;
        s.panel.bots.open_group("bot-group-growth".into());
    });
    assert!(ui.shows("bot-group-joined-pane"));
    assert!(ui.shows("group-member-chip-bot-sol"));
    assert!(ui.shows("bot-group-composer"));

    // Typing @ opens mention popover with group member bots
    ui.update(|s| {
        s.panel.bots.group_composer_mut("bot-group-growth").text = "@".into();
        s.panel.bots.group_composer_mut("bot-group-growth").focus = 1;
        s.panel.bots.group_composer_mut("bot-group-growth").anchor = 1;
    });
    assert!(ui.shows("bot-group-mention-popover"));
    ui.click("bot-mention-bot-sol");
    assert!(
        ui.state()
            .panel
            .bots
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
