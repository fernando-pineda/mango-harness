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

fn populate_320_opencode_models(state: &mut mh_protocol::WorkspaceState) {
    let sub_providers = [
        ("amazon-bedrock", "Amazon Bedrock"),
        ("openrouter/anthropic", "OpenRouter / Anthropic"),
        ("openrouter/google", "OpenRouter / Google"),
        ("openrouter/openai", "OpenRouter / OpenAI"),
        ("fireworks-ai", "Fireworks AI"),
        ("deepseek", "DeepSeek"),
        ("together-ai", "Together AI"),
        ("groq", "Groq"),
    ];
    let families = [
        ("claude-fable-5-sonnet", "Claude Fable 5 Sonnet"),
        ("claude-fable-5-opus", "Claude Fable 5 Opus"),
        ("claude-fable-5-haiku", "Claude Fable 5 Haiku"),
        ("gemini-2.5-pro", "Gemini 2.5 Pro"),
        ("gemini-2.5-flash", "Gemini 2.5 Flash"),
        ("gpt-5-codex", "GPT-5 Codex"),
        ("deepseek-r1-0528", "DeepSeek R1 0528"),
        ("qwen3-coder-480b", "Qwen3 Coder 480B"),
        ("kimi-k2-thinking", "Kimi K2 Thinking"),
        ("llama-4-maverick", "Llama 4 Maverick"),
    ];
    let mut models = Vec::with_capacity(320);
    let mut model_names = std::collections::BTreeMap::new();
    for i in 0..320usize {
        let (sub_id, sub_label) = sub_providers[i % sub_providers.len()];
        let (fam_id, fam_label) = families[(i / sub_providers.len()) % families.len()];
        let rev = i / (sub_providers.len() * families.len());
        let id = format!("{sub_id}/us.{fam_id}-20260{:02}-v{rev}:0", (i % 9) + 1);
        // Deliberately introduce periodic display collisions to exercise disambiguation.
        let display = if rev.is_multiple_of(2) {
            format!("{sub_label} / {fam_label} (20260{})", (i % 9) + 1)
        } else {
            format!("{sub_label} / {fam_label}")
        };
        models.push(id.clone());
        model_names.insert(id, display);
    }
    if let Some(p) = state
        .providers
        .providers
        .iter_mut()
        .find(|p| p.id == "opencode")
    {
        p.models = models;
        p.model_names = model_names;
    } else {
        state
            .providers
            .providers
            .push(mh_protocol::providers::Provider {
                id: "opencode".into(),
                label: "OpenCode".into(),
                available: true,
                models,
                model_names,
                efforts: vec!["low".into(), "medium".into(), "high".into(), "xhigh".into()],
                model_efforts: std::collections::BTreeMap::new(),
                commands: Vec::new(),
                usage: None,
                unavailable_reason: None,
            });
    }
    if let Some(cfg) = state
        .settings
        .providers
        .iter_mut()
        .find(|p| p.id == "opencode")
    {
        cfg.enabled = true;
    }
    if let Some(bot) = state.agents.agents.iter_mut().find(|a| a.is_bot()) {
        bot.provider = "opencode".into();
        bot.model = Some("amazon-bedrock/us.claude-fable-5-sonnet-202601-v0:0".into());
        bot.effort = Some("high".into());
    }
}

#[test]
#[ignore = "performance benchmark run manually before/after optimization"]
fn bot_model_picker_perf_bench_320_models() {
    use std::time::Instant;

    fn median_ms(samples: &mut [f64]) -> f64 {
        samples.sort_by(|a, b| a.total_cmp(b));
        samples[samples.len() / 2]
    }

    let mut state = AppState::demo();
    state.edit_offline(populate_320_opencode_models);
    let mut rt =
        crate::app_with(state).headless_runtime((1440.0, 900.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    rt.settle_all();
    rt.frame(FRAME);

    // 1. Open/close timing (5 iterations)
    let mut open_ms = Vec::new();
    for _ in 0..5 {
        let t0 = Instant::now();
        rt.click("agent-composer-provider");
        rt.frame(FRAME);
        open_ms.push(t0.elapsed().as_secs_f64() * 1000.0);
        rt.settle_all();
        rt.frame(FRAME);
        // Close via Escape for next sample
        rt.key(KeyEvent {
            key: Key::Escape,
            mods: Mods::default(),
        });
        rt.frame(FRAME);
        rt.settle_all();
        rt.frame(FRAME);
    }

    // Re-open and inspect element counts
    rt.click("agent-composer-provider");
    rt.frame(FRAME);
    rt.settle_all();
    rt.frame(FRAME);

    let all_elements = rt.elements();
    let total_els = all_elements.iter().filter(|e| !e.exiting).count();
    let model_row_els = all_elements
        .iter()
        .filter(|e| {
            !e.exiting
                && e.key
                    .as_deref()
                    .is_some_and(|k| k.starts_with("agent-composer-model-"))
        })
        .count();

    // 2. Focus search input and hover sweep across visible rows
    rt.click("agent-composer-model-search");
    rt.frame(FRAME);
    let focus_before_hover = focused(&rt);
    let menu_rect = element(&rt, "agent-composer-provider-menu").rect;
    let visible_rows: Vec<(f32, f32)> = rt
        .elements()
        .into_iter()
        .filter(|e| {
            !e.exiting
                && e.key
                    .as_deref()
                    .is_some_and(|k| k.starts_with("agent-composer-model-"))
                && e.rect[3] > 0.0
                && e.rect[1] >= menu_rect[1]
                && e.rect[1] + e.rect[3] <= menu_rect[1] + menu_rect[3]
        })
        .take(8)
        .map(|e| (e.rect[0] + e.rect[2] * 0.5, e.rect[1] + e.rect[3] * 0.5))
        .collect();

    let mut hover_samples = Vec::new();
    for _ in 0..3 {
        let t0 = Instant::now();
        for &(x, y) in &visible_rows {
            rt.pointer_move(x, y);
            rt.frame(FRAME);
        }
        hover_samples.push(t0.elapsed().as_secs_f64() * 1000.0);
    }
    let focus_after_hover = focused(&rt);

    // 3. Typing incremental search query (12 keystrokes + clear)
    let mut type_samples = Vec::new();
    let chars = ["b", "e", "d", "r", "o", "c", "k", " ", "o", "p", "u", "s"];
    for _ in 0..5 {
        rt.click("agent-composer-model-search");
        rt.frame(FRAME);
        let t0 = Instant::now();
        for ch in chars {
            rt.key(KeyEvent {
                key: Key::Text(ch.into()),
                mods: Mods::default(),
            });
            rt.frame(FRAME);
        }
        rt.click("agent-composer-model-search-clear");
        rt.frame(FRAME);
        type_samples.push(t0.elapsed().as_secs_f64() * 1000.0);
    }

    // 4. Scroll sweep (12 wheel steps down)
    let scroll_point = visible_rows
        .first()
        .copied()
        .unwrap_or((menu_rect[0] + 120.0, menu_rect[1] + 200.0));
    let mut scroll_samples = Vec::new();
    for _ in 0..3 {
        let t0 = Instant::now();
        for _ in 0..12 {
            rt.wheel_xy(scroll_point.0, scroll_point.1, 0.0, -48.0);
            rt.frame(FRAME);
        }
        scroll_samples.push(t0.elapsed().as_secs_f64() * 1000.0);
    }

    println!(
        "PICKER_BENCH total_els={total_els} model_row_els={model_row_els} \
         visible_rows={} focus_before={focus_before_hover} focus_after_hover={focus_after_hover} \
         open_med_ms={:.2} hover8_med_ms={:.2} type12_med_ms={:.2} scroll12_med_ms={:.2}",
        visible_rows.len(),
        median_ms(&mut open_ms),
        median_ms(&mut hover_samples),
        median_ms(&mut type_samples),
        median_ms(&mut scroll_samples),
    );
}

#[test]
fn bot_model_picker_virtualizes_large_catalog_caches_index_and_keeps_search_focus_on_hover() {
    let mut state = AppState::demo();
    state.edit_offline(populate_320_opencode_models);
    let mut rt =
        crate::app_with(state).headless_runtime((1440.0, 900.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    settle(&mut rt);

    crate::ui::provider_picker::reset_catalog_build_count();

    // Open bot composer model picker with 320 OpenCode models.
    rt.click("agent-composer-provider");
    settle(&mut rt);
    assert!(shown(&rt, "agent-composer-provider-menu"));
    assert!(rt.duplicate_keys().is_empty());

    // Virtualization must keep mounted model rows bounded instead of mounting all 321 rows.
    let mounted_rows = rt
        .elements()
        .iter()
        .filter(|e| {
            !e.exiting
                && e.key
                    .as_deref()
                    .is_some_and(|k| k.starts_with("agent-composer-model-"))
        })
        .count();
    assert!(
        mounted_rows > 0 && mounted_rows <= 28,
        "expected virtualized picker to mount a bounded window of rows, got {mounted_rows}"
    );
    let builds_after_open = crate::ui::provider_picker::catalog_build_count();
    assert!(
        builds_after_open <= 1,
        "expected at most 1 catalog build on open, got {builds_after_open}"
    );

    // Focus search input and sweep pointer across visible rows: hover must NOT steal search focus
    // and must NOT rebuild the catalog.
    rt.click("agent-composer-model-search");
    rt.frame(FRAME);
    assert_eq!(focused(&rt), "agent-composer-model-search");

    let menu_rect = element(&rt, "agent-composer-provider-menu").rect;
    let visible_rows: Vec<(f32, f32)> = rt
        .elements()
        .into_iter()
        .filter(|e| {
            !e.exiting
                && e.key
                    .as_deref()
                    .is_some_and(|k| k.starts_with("agent-composer-model-"))
                && e.rect[3] > 0.0
                && e.rect[1] >= menu_rect[1]
                && e.rect[1] + e.rect[3] <= menu_rect[1] + menu_rect[3]
        })
        .take(5)
        .map(|e| (e.rect[0] + e.rect[2] * 0.5, e.rect[1] + e.rect[3] * 0.5))
        .collect();
    assert!(!visible_rows.is_empty());
    for &(x, y) in &visible_rows {
        rt.pointer_move(x, y);
        rt.frame(FRAME);
    }
    assert_eq!(
        focused(&rt),
        "agent-composer-model-search",
        "hovering model rows must not steal focus from the search input"
    );

    // Incremental typing and scrolling must reuse the cached catalog without rebuilding it.
    for ch in ["b", "e", "d", "r", "o", "c", "k", " ", "o", "p", "u", "s"] {
        rt.key(KeyEvent {
            key: Key::Text(ch.into()),
            mods: Mods::default(),
        });
        rt.frame(FRAME);
    }
    settle(&mut rt);
    assert_eq!(
        crate::ui::provider_picker::catalog_build_count(),
        builds_after_open,
        "typing search queries must not rebuild the prepared model catalog"
    );

    // Picking a filtered model updates the bot model optimistically right away.
    let target_key = "agent-composer-model-amazon-bedrock-us.claude-fable-5-opus-2026009-v0:0";
    assert!(shown(&rt, target_key));
    rt.click(target_key);
    settle(&mut rt);
    let updated_model = rt
        .state
        .client
        .state()
        .agents
        .agents
        .iter()
        .find(|a| a.is_bot())
        .and_then(|a| a.model.as_deref());
    assert_eq!(
        updated_model,
        Some("amazon-bedrock/us.claude-fable-5-opus-2026009-v0:0")
    );
}

#[test]
fn opencode_issue_219_per_model_efforts_render_adapt_and_hide_slider() {
    use mh_i18n::Lang;

    for (lang, none_label, high_label) in [
        (Lang::En, "Effort: None", "Effort: High"),
        (Lang::Es, "Esfuerzo: Ninguno", "Esfuerzo: Alto"),
    ] {
        let mut state = AppState::demo_in(lang);
        state.nav.bots_v2 = false;
        scenes::composer_provider_opencode_hy4(&mut state);
        let mut rt = Runtime::new(
            state,
            crate::app::view,
            (1440.0, 900.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        settle(&mut rt);

        // hy4-flash-free exposes only ["none", "high"] in canonical order.
        assert!(shown(&rt, "composer-effort-track"));
        let none_el = element(&rt, "composer-effort-none");
        let high_el = element(&rt, "composer-effort-high");
        assert!(
            none_el.rect[0] < high_el.rect[0],
            "{lang:?}: none must precede high"
        );
        assert_eq!(none_el.label.as_deref(), Some(none_label));
        assert_eq!(high_el.label.as_deref(), Some(high_label));
        for absent in [
            "composer-effort-minimal",
            "composer-effort-low",
            "composer-effort-medium",
            "composer-effort-xhigh",
            "composer-effort-max",
        ] {
            assert!(!shown(&rt, absent), "{lang:?}: unexpected {absent} on hy4");
        }

        // Select "none", then switch to deepseek-v4.1-flash-free (["low", "high", "max"]).
        rt.click("composer-effort-none");
        settle(&mut rt);
        assert_eq!(rt.state.client.state().settings.chief.effort, "none");

        rt.click("composer-model-opencode-deepseek-v4.1-flash-free");
        settle(&mut rt);
        assert_eq!(
            rt.state.client.state().settings.chief.effort,
            "",
            "{lang:?}: incompatible 'none' effort must clear on deepseek"
        );
        let opencode_cfg = rt
            .state
            .client
            .state()
            .settings
            .providers
            .iter()
            .find(|p| p.id == "opencode")
            .unwrap();
        assert_eq!(opencode_cfg.default_effort, "");
        assert!(shown(&rt, "composer-effort-low"));
        assert!(shown(&rt, "composer-effort-high"));
        assert!(shown(&rt, "composer-effort-max"));
        for absent in [
            "composer-effort-none",
            "composer-effort-minimal",
            "composer-effort-medium",
            "composer-effort-xhigh",
        ] {
            assert!(
                !shown(&rt, absent),
                "{lang:?}: unexpected {absent} on deepseek"
            );
        }
        let trigger_label = element(&rt, "composer-provider").label.unwrap_or_default();
        assert!(
            !trigger_label.contains('·'),
            "{lang:?}: trigger must not show stale effort badge: {trigger_label}"
        );

        // Select "high", then switch to big-pickle (known empty efforts []).
        rt.click("composer-effort-high");
        settle(&mut rt);
        assert_eq!(rt.state.client.state().settings.chief.effort, "high");
        assert!(
            element(&rt, "composer-provider")
                .label
                .unwrap_or_default()
                .contains('·')
        );

        type_in(&mut rt, "composer-model-search", "big-pickle");
        settle(&mut rt);
        rt.click("composer-model-opencode-big-pickle");
        settle(&mut rt);
        assert!(
            !shown(&rt, "composer-effort-track"),
            "{lang:?}: slider must hide completely on no-effort model"
        );
        assert_eq!(rt.state.client.state().settings.chief.effort, "");
        let opencode_cfg = rt
            .state
            .client
            .state()
            .settings
            .providers
            .iter()
            .find(|p| p.id == "opencode")
            .unwrap();
        assert_eq!(opencode_cfg.default_effort, "");
        let trigger_label = element(&rt, "composer-provider").label.unwrap_or_default();
        assert!(
            !trigger_label.contains('·'),
            "{lang:?}: trigger must omit effort on no-effort model: {trigger_label}"
        );
    }
}

#[test]
fn legacy_provider_without_model_efforts_uses_provider_wide_efforts() {
    let mut rt = demo(|s| {
        scenes::composer_provider(s);
        s.edit_offline(|state| {
            state.settings.chief.provider = "anthropic".into();
            state.settings.chief.effort = "high".into();
            for p in &mut state.providers.providers {
                p.model_efforts.clear();
            }
        });
    });
    settle(&mut rt);

    // Anthropic keeps provider-wide ["low", "medium", "high", "max"] even with empty model_efforts.
    rt.click("composer-model-claude-sonnet-4.6");
    settle(&mut rt);
    assert!(shown(&rt, "composer-effort-max"));
    rt.click("composer-effort-max");
    settle(&mut rt);
    assert_eq!(rt.state.client.state().settings.chief.effort, "max");

    // Switching to Google clears unsupported "max" (Google has ["low", "medium", "high"]).
    rt.click("composer-provider-google");
    settle(&mut rt);
    assert_eq!(rt.state.client.state().settings.chief.effort, "");
    assert!(!shown(&rt, "composer-effort-max"));

    // Selecting "high" on Google and switching back to Anthropic keeps "high".
    rt.click("composer-effort-high");
    settle(&mut rt);
    rt.click("composer-provider-anthropic");
    settle(&mut rt);
    assert_eq!(rt.state.client.state().settings.chief.effort, "high");
}
