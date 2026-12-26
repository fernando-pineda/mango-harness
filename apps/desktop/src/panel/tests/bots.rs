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
