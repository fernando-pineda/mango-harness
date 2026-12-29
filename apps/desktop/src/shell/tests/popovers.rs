use mh_protocol::learning::Store;
use mh_protocol::settings::Project;
use rune::{Key, KeyEvent, Mods, Runtime};

use super::{FRAME, composer, demo, element, hover, press, scenes, shown, type_in};
use crate::app::AppState;

const EMPTY_PLACE: (f32, f32) = (30.0, 400.0);

fn focused(rt: &Runtime<AppState>) -> String {
    let mut every = rt.elements().into_iter();
    let focused = every.find(|e| e.focused).and_then(|e| e.key);
    focused.unwrap_or_default()
}

fn settle(rt: &mut Runtime<AppState>) {
    rt.settle_all();
    rt.frame(FRAME);
}

fn strike(rt: &mut Runtime<AppState>, key: Key) {
    press(rt, key);
    settle(rt);
}

fn back_tab(rt: &mut Runtime<AppState>) {
    rt.key(KeyEvent {
        key: Key::Tab,
        mods: Mods {
            shift: true,
            ..Mods::default()
        },
    });
    settle(rt);
}

fn press_with_keys(rt: &mut Runtime<AppState>, key: &'static str) {
    rt.update(|_, tx| tx.focus(key, true));
    rt.frame(FRAME);
    strike(rt, Key::Enter);
}

fn press_at(rt: &mut Runtime<AppState>, (x, y): (f32, f32)) {
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}

fn open_more(rt: &mut Runtime<AppState>) {
    rt.update(|_, tx| tx.focus("msg-m5", true));
    settle(rt);
    press_with_keys(rt, "msg-m5-more");
}

fn lit(rt: &Runtime<AppState>) -> usize {
    rt.state.shell.picker.as_ref().unwrap().index
}

fn is_in_view(rt: &Runtime<AppState>, row: &str) -> bool {
    let [_, top, _, height] = element(rt, "picker-list").rect;
    let [_, y, _, h] = element(rt, row).rect;
    top <= y && y + h <= top + height
}

fn twelve_projects(s: &mut AppState) {
    s.edit_offline(|w| {
        w.agents.agents.clear();
        w.settings.projects = (0..12)
            .map(|n| Project {
                id: format!("app-{n:02}"),
                ..Project::default()
            })
            .collect();
    });
}

#[test]
fn popovers_grow_from_the_side_of_their_trigger() {
    let mut rt = demo(scenes::chief_learning_bg);
    hover(&mut rt, "msg-m5");
    for (trigger, surface, right, bottom) in [
        ("msg-m5-more", "msg-more", 0.0, 0.0),
        ("learning-indicator", "learning-popover", 0.0, 1.0),
        ("usage-google", "usage-popover", 1.0, 0.0),
    ] {
        rt.click(trigger);
        rt.frame(0.03);
        let opening = element(&rt, surface);
        settle(&mut rt);
        let open = element(&rt, surface);
        assert!(opening.scale < open.scale, "{surface} does not grow");
        let corner = |[x, y, w, h]: [f32; 4]| (x + w * right, y + h * bottom);
        let (from, to) = (corner(opening.rect), corner(open.rect));
        assert!(
            (from.0 - to.0).abs() < 0.1 && (from.1 - to.1).abs() < 0.1,
            "{surface} grows from {from:?}, not from {to:?}"
        );
        strike(&mut rt, Key::Escape);
        assert!(!shown(&rt, surface), "{surface} is still open");
    }
}

#[test]
fn the_message_menu_works_with_the_keyboard() {
    let mut rt = demo(|_| {});
    open_more(&mut rt);
    assert_eq!(focused(&rt), "msg-more-quote");
    strike(&mut rt, Key::Down);
    assert_eq!(focused(&rt), "msg-more-reuse");
    strike(&mut rt, Key::Tab);
    assert_eq!(focused(&rt), "msg-more-reuse");
    strike(&mut rt, Key::Escape);
    assert!(!shown(&rt, "msg-more"));
    assert_eq!(focused(&rt), "msg-m5-more");
    strike(&mut rt, Key::Enter);
    strike(&mut rt, Key::Enter);
    assert!(rt.state.toasts.last().is_some());
    assert_eq!(focused(&rt), "msg-m5-more");
}

#[test]
fn a_row_picked_with_the_pointer_gives_the_focus_back_to_the_menu_button() {
    let mut rt = demo(|_| {});
    hover(&mut rt, "msg-m5");
    rt.click("msg-m5-more");
    settle(&mut rt);
    rt.click("msg-more-quote");
    settle(&mut rt);
    assert_eq!(focused(&rt), "msg-m5-more");
}

#[test]
fn arrows_change_the_learning_tab_and_tab_stays_inside() {
    let mut rt = demo(scenes::chief_learning_bg);
    press_with_keys(&mut rt, "learning-indicator");
    assert_eq!(focused(&rt), "learning-memorias");
    strike(&mut rt, Key::Right);
    assert!(rt.state.shell.learning_tab == Store::Wiki);
    for stop in ["learning-close", "learning-wiki", "learning-close"] {
        strike(&mut rt, Key::Tab);
        assert_eq!(focused(&rt), stop);
    }
    strike(&mut rt, Key::Escape);
    assert_eq!(focused(&rt), "learning-indicator");
    strike(&mut rt, Key::Enter);
    assert_eq!(focused(&rt), "learning-wiki");
}

#[test]
fn a_press_on_a_popover_does_not_let_tab_leave_it() {
    let mut rt = demo(scenes::chief_learning_bg);
    rt.click("learning-indicator");
    settle(&mut rt);
    rt.click("learning-mem-shield");
    strike(&mut rt, Key::Tab);
    assert_eq!(focused(&rt), "learning-close");
    strike(&mut rt, Key::Escape);
    type_in(&mut rt, composer::COMPOSER, "#");
    settle(&mut rt);
    let [x, y, width, _] = element(&rt, "picker").rect;
    press_at(&mut rt, (x + width / 2.0, y + 2.0));
    assert_eq!(focused(&rt), composer::COMPOSER);
}

#[test]
fn a_message_removed_with_its_menu_open_closes_the_menu() {
    let mut rt = demo(|_| {});
    open_more(&mut rt);
    rt.state
        .edit_offline(|w| w.chat.messages.retain(|m| m.id != "m5"));
    settle(&mut rt);
    assert!(rt.state.shell.more.is_none());
    hover(&mut rt, "msg-m3");
    assert!(shown(&rt, "msg-m3-copy"));
}

#[test]
fn the_usage_popover_takes_the_focus_and_returns_it() {
    let mut rt = demo(|_| {});
    press_with_keys(&mut rt, "usage-google");
    assert_eq!(focused(&rt), "usage-popover");
    strike(&mut rt, Key::Tab);
    assert_eq!(focused(&rt), "usage-popover");
    strike(&mut rt, Key::Escape);
    assert!(rt.state.shell.usage.is_none());
    assert_eq!(focused(&rt), "usage-google");
}

#[test]
fn the_lit_project_stays_in_view_and_follows_the_pointer() {
    let mut rt = demo(twelve_projects);
    type_in(&mut rt, composer::COMPOSER, "#");
    for _ in 0..9 {
        strike(&mut rt, Key::Down);
    }
    assert!(is_in_view(&rt, "pick-app-09"));
    strike(&mut rt, Key::Text("a".into()));
    assert_eq!(lit(&rt), 0);
    assert!(is_in_view(&rt, "pick-app-00"));
    for _ in 0..9 {
        strike(&mut rt, Key::Down);
    }
    hover(&mut rt, "pick-app-07");
    assert_eq!(lit(&rt), 7);
    for _ in 0..6 {
        strike(&mut rt, Key::Up);
    }
    assert_eq!(lit(&rt), 1);
    let nodes = rt.accessibility_tree().nodes;
    let active = nodes.iter().find_map(|(_, node)| node.active_descendant());
    let row = nodes.iter().find(|(id, _)| Some(*id) == active);
    assert_eq!(row.and_then(|(_, node)| node.label()), Some("app-01"));
}

#[test]
fn a_pointer_that_rests_where_the_picker_opens_does_not_choose() {
    let mut rt = demo(twelve_projects);
    type_in(&mut rt, composer::COMPOSER, "#");
    hover(&mut rt, "pick-app-03");
    strike(&mut rt, Key::Escape);
    strike(&mut rt, Key::Text(" #".into()));
    assert!(shown(&rt, "picker"));
    assert_eq!(lit(&rt), 0);
}

#[test]
fn escape_clears_the_project_search_before_it_closes() {
    let mut rt = demo(|_| {});
    type_in(&mut rt, composer::COMPOSER, "#");
    type_in(&mut rt, "picker-search", "web");
    strike(&mut rt, Key::Escape);
    assert!(shown(&rt, "pick-shield"));
    assert_eq!(focused(&rt), "picker-search");
    strike(&mut rt, Key::Escape);
    assert!(rt.state.shell.picker.is_none());
    assert_eq!(focused(&rt), composer::COMPOSER);
}

#[test]
fn the_picker_closes_when_the_focus_or_a_press_goes_elsewhere() {
    let mut rt = demo(|_| {});
    type_in(&mut rt, composer::COMPOSER, "#");
    rt.click("picker-search");
    settle(&mut rt);
    assert!(shown(&rt, "picker"));
    press_at(&mut rt, EMPTY_PLACE);
    assert!(rt.state.shell.picker.is_none());
    type_in(&mut rt, composer::COMPOSER, " #");
    settle(&mut rt);
    assert!(shown(&rt, "picker"));
    back_tab(&mut rt);
    assert!(rt.state.shell.picker.is_none());
}

#[test]
fn opencode_provider_picker_renders_distinct_legible_composite_models_and_searches_both_full_and_id()
 {
    let mut rt = demo(scenes::composer_provider_opencode);
    settle(&mut rt);

    let menu_el = element(&rt, "composer-provider-menu");
    assert!(
        menu_el.rect[2] >= 350.0,
        "provider popover should be widened for legible model names, got {}",
        menu_el.rect[2]
    );

    let every = rt.elements();
    let visible_texts: Vec<&str> = every
        .iter()
        .filter(|e| !e.exiting)
        .filter_map(|e| e.text.as_deref())
        .collect();
    for expected in [
        "Claude Fable 5 Sonnet (20250514)",
        "Claude Fable 5 Sonnet Extended Thinking (1M Context)",
        "Claude Fable 5 Opus (20250601)",
        "Claude Fable 5 Haiku Fast (20250615)",
        "Amazon Bedrock",
    ] {
        assert!(
            visible_texts.contains(&expected),
            "expected '{expected}' to be visible in picker, got {visible_texts:?}"
        );
    }
    // Primary row text should not be prefixed with "Amazon Bedrock / "
    assert!(
        !visible_texts
            .iter()
            .any(|t| t.starts_with("Amazon Bedrock / ")),
        "composite sub-provider prefix should be separated into caption: {visible_texts:?}"
    );

    // Search by sub-provider + model keyword
    type_in(&mut rt, "composer-model-search", "bedrock opus");
    settle(&mut rt);
    assert!(shown(
        &rt,
        "composer-model-amazon-bedrock-us.anthropic.claude-fable-5-opus-20250601-v1:0"
    ));
    assert!(!shown(
        &rt,
        "composer-model-amazon-bedrock-us.anthropic.claude-fable-5-haiku-20250615-v1:0"
    ));

    // Clear and search by raw model id fragment
    rt.click("composer-model-search-clear");
    settle(&mut rt);
    type_in(&mut rt, "composer-model-search", "20250615-v1:0");
    settle(&mut rt);
    assert!(shown(
        &rt,
        "composer-model-amazon-bedrock-us.anthropic.claude-fable-5-haiku-20250615-v1:0"
    ));
    assert!(!shown(
        &rt,
        "composer-model-amazon-bedrock-us.anthropic.claude-fable-5-opus-20250601-v1:0"
    ));

    // Selecting the model updates the provider default model
    rt.click("composer-model-amazon-bedrock-us.anthropic.claude-fable-5-haiku-20250615-v1:0");
    settle(&mut rt);
    let selected = rt
        .state
        .client
        .state()
        .settings
        .providers
        .iter()
        .find(|p| p.id == "opencode")
        .map(|p| p.default_model.as_str());
    assert_eq!(
        selected,
        Some("amazon-bedrock/us.anthropic.claude-fable-5-haiku-20250615-v1:0")
    );
}

#[test]
fn opencode_provider_picker_disambiguates_duplicate_model_display_names() {
    let mut rt = demo(|s| {
        scenes::composer_provider_opencode(s);
        s.edit_offline(|state| {
            if let Some(p) = state
                .providers
                .providers
                .iter_mut()
                .find(|p| p.id == "opencode")
            {
                p.models = vec![
                    "amazon-bedrock/us.anthropic.claude-fable-5-v1:0".into(),
                    "amazon-bedrock/eu.anthropic.claude-fable-5-v1:0".into(),
                    "us/claude-fable-5".into(),
                    "eu/claude-fable-5".into(),
                ];
                p.model_names = [
                    (
                        "amazon-bedrock/us.anthropic.claude-fable-5-v1:0".into(),
                        "Amazon Bedrock / Claude Fable 5".into(),
                    ),
                    (
                        "amazon-bedrock/eu.anthropic.claude-fable-5-v1:0".into(),
                        "Amazon Bedrock / Claude Fable 5".into(),
                    ),
                    (
                        "us/claude-fable-5".into(),
                        "Amazon Bedrock / Claude Fable 5 Regional".into(),
                    ),
                    (
                        "eu/claude-fable-5".into(),
                        "Amazon Bedrock / Claude Fable 5 Regional".into(),
                    ),
                ]
                .into_iter()
                .collect();
            }
        });
    });
    settle(&mut rt);
    let visible_texts: Vec<String> = rt
        .elements()
        .into_iter()
        .filter(|e| !e.exiting)
        .filter_map(|e| e.text)
        .collect();
    assert!(
        visible_texts.contains(&"Amazon Bedrock · us.anthropic.claude-fable-5-v1:0".to_owned()),
        "expected US disambiguator caption, got {visible_texts:?}"
    );
    assert!(
        visible_texts.contains(&"Amazon Bedrock · eu.anthropic.claude-fable-5-v1:0".to_owned()),
        "expected EU disambiguator caption, got {visible_texts:?}"
    );
    // When trailing segments also collide (`us/claude-fable-5` vs `eu/claude-fable-5`), use full ID
    assert!(
        visible_texts.contains(&"Amazon Bedrock · us/claude-fable-5".to_owned()),
        "expected full-id US disambiguator caption, got {visible_texts:?}"
    );
    assert!(
        visible_texts.contains(&"Amazon Bedrock · eu/claude-fable-5".to_owned()),
        "expected full-id EU disambiguator caption, got {visible_texts:?}"
    );
}
