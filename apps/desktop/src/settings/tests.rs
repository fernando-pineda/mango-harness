use std::net::{Ipv4Addr, TcpListener};
use std::time::Duration;

use mh_client::{Client, Failure, Pairing, Problem};
use mh_i18n::Lang;
use mh_protocol::connectors::{self, Credential, Credentials, Server};
use mh_protocol::settings::{self, Theme};
use mh_protocol::{Command, Event, WorkspaceState};
use rune::{Cx, El, Env, Key, KeyEvent, Runtime, TextEdit, col, el};

use super::drafts::{Field, commit, edit, edit_mut};
use super::login::LIFETIME;
use super::login::tests::{authorization, closes, expect_on_a_free_port, visit, woken_by};
use super::servers::log_in;
use super::{NAV, mobile, open, poll, texts};
use crate::app::{self, AppState, JourneysView, SettingsSection};

const STEP: f32 = 1.0 / 60.0;

fn at(section: SettingsSection) -> Runtime<AppState> {
    at_in(section, Lang::En)
}

fn at_in(section: SettingsSection, lang: Lang) -> Runtime<AppState> {
    let mut state = AppState::demo_in(lang);
    open(&mut state, section);
    let mut rt = Runtime::new(state, app::view, (1440.0, 900.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

fn click(rt: &mut Runtime<AppState>, key: &str) {
    rt.click(key);
    rt.frame(STEP.into());
}

fn press(rt: &mut Runtime<AppState>, key: Key) {
    rt.key(KeyEvent::from(key));
    rt.frame(STEP.into());
}

fn press_on(rt: &mut Runtime<AppState>, key: &'static str, by_keys: bool) {
    if by_keys {
        rt.update(move |_, tx| tx.focus(key, true));
        rt.frame(STEP.into());
        press(rt, Key::Enter);
    } else {
        click(rt, key);
    }
    rt.frame(STEP.into());
}

fn focused(rt: &Runtime<AppState>) -> String {
    let mut every = rt.elements().into_iter();
    every
        .find(|e| e.focused)
        .map(|e| e.path)
        .unwrap_or_default()
}

fn replace(rt: &mut Runtime<AppState>, field: Field, text: &str) {
    *edit_mut(field)(&mut rt.state) = TextEdit::new(text);
    rt.invalidate();
    rt.frame(STEP.into());
}

fn shows(rt: &Runtime<AppState>, text: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| !e.exiting && e.text.as_deref() == Some(text))
}

fn sent(rt: &Runtime<AppState>) -> &[Command] {
    rt.state.client.sent()
}

fn settings(rt: &Runtime<AppState>) -> &settings::State {
    &rt.state.client.state().settings
}

fn servers(rt: &Runtime<AppState>) -> &[Server] {
    &rt.state.client.state().connectors.servers
}

fn tool(rt: &Runtime<AppState>, server: &str, name: &str) -> bool {
    let server = servers(rt).iter().find(|s| s.id == server).unwrap();
    server
        .tools
        .iter()
        .find(|t| t.name == name)
        .unwrap()
        .enabled
}

#[test]
fn sidebar_reaches_every_section_without_clashing_keys() {
    let mut rt = at(SettingsSection::General);
    let pages = Lang::ALL
        .into_iter()
        .flat_map(|lang| NAV.map(|nav| (lang, nav)));
    for (lang, (section, id, _, _)) in pages {
        click(&mut rt, "settings-nav-general");
        click(&mut rt, &format!("language-{}", lang.code()));
        click(&mut rt, &format!("settings-nav-{id}"));
        assert_eq!(rt.state.nav.settings, Some(section));
        assert!(rt.duplicate_keys().is_empty(), "{id}");
    }
}

#[test]
fn closes_with_its_button_escape_and_the_scrim() {
    let mut rt = at(SettingsSection::General);
    click(&mut rt, "settings-close");
    assert_eq!(rt.state.nav.settings, None);

    let mut rt = at(SettingsSection::General);
    press(&mut rt, Key::Escape);
    assert_eq!(rt.state.nav.settings, None);

    let mut rt = at(SettingsSection::General);
    rt.pointer_down(60.0, 500.0);
    rt.pointer_up(60.0, 500.0);
    rt.frame(STEP.into());
    assert_eq!(rt.state.nav.settings, None);
}

fn at_legacy(section: SettingsSection) -> Runtime<AppState> {
    let mut state = AppState::demo();
    state.nav.bots_v2 = false;
    open(&mut state, section);
    let mut rt = Runtime::new(state, app::view, (1440.0, 900.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

#[test]
fn one_click_on_journeys_closes_settings_and_opens_them() {
    let mut rt = at_legacy(SettingsSection::Projects);
    click(&mut rt, "topbar-journeys");
    assert_eq!(rt.state.nav.settings, None);
    assert_eq!(rt.state.nav.journeys, Some(JourneysView::List));
}

#[test]
fn journeys_under_settings_come_back_with_their_button() {
    let mut rt = at_legacy(SettingsSection::General);
    rt.state.nav.journeys = Some(JourneysView::List);
    rt.invalidate();
    rt.frame(STEP.into());
    click(&mut rt, "topbar-journeys");
    assert_eq!(rt.state.nav.settings, None);
    assert_eq!(rt.state.nav.journeys, Some(JourneysView::List));
}

#[test]
fn every_control_stays_inside_a_small_window() {
    let sections = NAV.map(|(section, ..)| (section, None, false));
    let tools = (
        SettingsSection::Connectors,
        Some("slack".to_string()),
        false,
    );
    let adding = (SettingsSection::Projects, None, true);
    for (section, tools_of, adding_project) in sections.into_iter().chain([tools, adding]) {
        for lang in Lang::ALL {
            let mut state = AppState::demo_in(lang);
            open(&mut state, section);
            state.settings.tools_of = tools_of.clone();
            state.settings.adding_project = adding_project;
            let mut rt = Runtime::new(state, app::view, (980.0, 640.0), Env::new(true, 1.0));
            rt.frame(0.0);
            let shown = rt.elements();
            let window = shown.iter().find(|e| e.key.as_deref() == Some("settings"));
            let [left, _, width, _] = window.unwrap().rect;
            let controls = shown
                .iter()
                .filter(|e| e.focusable && e.path.contains("/settings/"));
            for control in controls {
                let [x, _, w, _] = control.rect;
                let fits = x >= left && x + w <= left + width;
                assert!(
                    fits,
                    "{section:?} {lang:?} {:?} {:?}",
                    control.key, control.rect
                );
            }
        }
    }
}

#[test]
fn tab_stays_in_settings_and_escape_closes_a_menu_first() {
    let mut rt = at(SettingsSection::General);
    for _ in 0..80 {
        press(&mut rt, Key::Tab);
        let shown = rt.elements();
        let focused = shown.iter().find(|e| e.focused).unwrap();
        assert!(focused.path.contains("/settings/"), "{}", focused.path);
    }
    click(&mut rt, "default-provider");
    assert!(rt.find("default-provider-menu").is_some());
    press(&mut rt, Key::Escape);
    assert_eq!(rt.state.settings.open_popover, None);
    assert_eq!(rt.state.nav.settings, Some(SettingsSection::General));
}

#[test]
fn what_settings_covers_stays_out_of_reach() {
    let rt = at(SettingsSection::General);
    let names = rt.accessibility_json().to_string();
    assert!(names.contains("settings") && !names.contains("bots-v2-sidebar"));

    let legacy = at_legacy(SettingsSection::General);
    let legacy_names = legacy.accessibility_json().to_string();
    assert!(legacy_names.contains("topbar-journeys") && !legacy_names.contains("chat-messages"));
}

#[test]
fn settings_layer_stays_pinned_so_opening_never_slides_from_the_bottom() {
    let mut rt = Runtime::new(
        AppState::demo(),
        app::view,
        (1440.0, 900.0),
        Env::new(true, 1.0),
    );
    rt.frame(0.0);
    let before = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("settings-layer"))
        .unwrap()
        .rect;
    assert_eq!(before, [0.0, 0.0, 1440.0, 900.0]);
    click(&mut rt, "topbar-settings");
    let after = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("settings-layer"))
        .unwrap()
        .rect;
    let scrim = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("settings-scrim"))
        .unwrap()
        .rect;
    assert_eq!(after, [0.0, 0.0, 1440.0, 900.0]);
    assert_eq!(scrim, [0.0, 0.0, 1440.0, 900.0]);
}

#[test]
fn escape_leaves_nested_views_before_closing() {
    let mut rt = at(SettingsSection::Connectors);
    click(&mut rt, "manage-slack");
    assert!(rt.find("connector-back").is_some());
    press(&mut rt, Key::Escape);
    assert!(rt.find("connector-search").is_some());
    click(&mut rt, "connector-add");
    assert!(rt.find("server-form").is_some());
    press(&mut rt, Key::Escape);
    assert!(rt.find("server-form").is_none());
    assert!(rt.state.nav.settings.is_some());
    press(&mut rt, Key::Escape);
    assert_eq!(rt.state.nav.settings, None);
}

#[test]
fn theme_choice_is_sent() {
    let mut rt = at(SettingsSection::General);
    click(&mut rt, "theme-light");
    assert_eq!(settings(&rt).general.theme, Theme::Light);
    assert_eq!(sent(&rt).len(), 1);
}

#[test]
fn the_marked_theme_is_the_one_on_screen_before_the_first_snapshot() {
    let mut rt = at(SettingsSection::General);
    rt.state.ready = false;
    rt.state.shell.last_look.look.theme = Theme::Light;
    rt.invalidate();
    rt.frame(STEP.into());
    assert!(!rt.state.dark());
    let marked = r#""key":"theme-light","name":"Light","role":"radio-button","states":["checked"]"#;
    assert!(rt.accessibility_json().to_string().contains(marked));
}

#[test]
fn the_language_applies_at_once() {
    let mut rt = at(SettingsSection::General);
    assert!(shows(&rt, "Theme") && shows(&rt, "Paired 12d ago"));
    click(&mut rt, "language-es");
    assert_eq!(settings(&rt).general.language, "es");
    assert!(shows(&rt, "Tema") && shows(&rt, "Vinculado hace 12d"));
    assert!(!shows(&rt, "Theme"));
    click(&mut rt, "language-en");
    assert!(shows(&rt, "Theme"));
    assert_eq!(sent(&rt).len(), 2);
}

#[test]
fn mobile_code_copies_its_link_and_renews_once_when_it_expires() {
    let mut rt = at(SettingsSection::General);
    assert!(rt.find("mobile-qr").is_none());
    click(&mut rt, "mobile-code");
    assert!(rt.find("mobile-qr").is_some());
    let Pairing::Ready { link, expires_at } = rt.state.client.pairing().clone() else {
        panic!("the demo has a link ready");
    };
    click(&mut rt, "mobile-copy");
    assert_eq!(rt.take_copy_request().as_deref(), Some(&*link));

    let asked = rt.state.client.revision();
    rt.state.frozen_now = Some(expires_at);
    rt.invalidate();
    for _ in 0..4 {
        rt.frame(STEP.into());
        rt.invalidate();
    }
    assert_eq!(rt.state.client.revision(), asked + 1);

    press(&mut rt, Key::Escape);
    assert!(rt.find("mobile-qr").is_none());
    assert!(rt.state.nav.settings.is_some());
}

fn popover(s: &AppState, cx: &mut Cx<AppState>, pairing: &Pairing) -> El {
    let anchor = el().key("mobile-code").size(80.0, 26.0);
    col()
        .child(anchor)
        .child(mobile::code(s, cx, &s.tokens(), pairing))
}

#[test]
fn the_phone_popover_takes_the_focus_and_keeps_tab_inside() {
    for by_keys in [true, false] {
        let mut rt = at(SettingsSection::General);
        press_on(&mut rt, "mobile-code", by_keys);
        for _ in 0..2 {
            assert!(focused(&rt).contains("mobile-popover"), "{}", focused(&rt));
            press(&mut rt, Key::Tab);
        }
        assert!(focused(&rt).ends_with("mobile-copy"), "{}", focused(&rt));
        press(&mut rt, Key::Escape);
        assert!(focused(&rt).ends_with("mobile-code"), "{}", focused(&rt));
    }
}

#[test]
fn the_phone_popover_keeps_the_focus_when_it_asks_for_another_code() {
    fn asking(s: &AppState, cx: &mut Cx<AppState>) -> El {
        cx.press_on_return();
        let pairing = match s.settings.code_asked_at {
            0 => Pairing::Failed(Problem::Offline),
            asked if asked < mh_fixtures::NOW_MS => Pairing::Ready {
                link: "mangoharness://connect".into(),
                expires_at: 0,
            },
            _ => Pairing::Requested,
        };
        let elsewhere = el().key("elsewhere").size(20.0, 20.0).focusable(true);
        popover(s, cx, &pairing).child(elsewhere)
    }
    let opened = |asked| {
        let mut state = AppState::demo();
        state.settings.code_asked_at = asked;
        let mut rt = Runtime::new(state, asking, (400.0, 400.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt
    };
    for by_keys in [true, false] {
        let mut retried = opened(0);
        press_on(&mut retried, "mobile-retry", by_keys);

        let mut expired = opened(mh_fixtures::NOW_MS - 59_999);
        press_on(&mut expired, "mobile-copy", by_keys);
        assert!(focused(&expired).ends_with("mobile-copy"));
        expired.state.frozen_now = Some(mh_fixtures::NOW_MS + 1);
        expired.invalidate();
        expired.frame(STEP.into());
        expired.frame(STEP.into());

        for mut rt in [retried, expired] {
            assert!(rt.find("mobile-retry").is_none() && rt.find("mobile-copy").is_none());
            rt.update(move |_, tx| assert_eq!(tx.focus_visible(), by_keys));
            press(&mut rt, Key::Tab);
            assert!(focused(&rt).ends_with("mobile-popover"), "{}", focused(&rt));
        }
    }
}

#[test]
fn a_refused_code_shows_the_reason_and_can_be_asked_again() {
    fn refused(s: &AppState, cx: &mut Cx<AppState>) -> El {
        popover(s, cx, &Pairing::Failed(Problem::Offline))
    }
    let mut state = AppState::demo();
    state.ready = false;
    state.shell.last_look.look.lang = Lang::Es;
    let mut rt = Runtime::new(state, refused, (400.0, 300.0), Env::new(true, 1.0));
    rt.frame(0.0);
    assert!(shows(&rt, "no hubo conexión con el daemon"));
    assert!(rt.find("mobile-copy").is_none());
    click(&mut rt, "mobile-retry");
    assert!(matches!(rt.state.client.pairing(), Pairing::Ready { .. }));
}

#[test]
fn an_expired_code_is_asked_again_at_most_once_a_minute() {
    fn expired(s: &AppState, cx: &mut Cx<AppState>) -> El {
        let link = "mangoharness://connect".into();
        popover(
            s,
            cx,
            &Pairing::Ready {
                link,
                expires_at: 0,
            },
        )
    }
    for (elapsed, requested) in [(59_999, false), (60_000, true)] {
        let mut state = AppState::demo();
        state.settings.code_asked_at = mh_fixtures::NOW_MS - elapsed;
        let mut rt = Runtime::new(state, expired, (400.0, 300.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt.frame(STEP.into());
        let asked = *rt.state.client.pairing() != Pairing::None;
        assert_eq!(asked, requested, "{elapsed} ms");
    }
}

#[test]
fn revoking_a_phone_removes_only_that_phone() {
    let mut rt = at(SettingsSection::General);
    assert!(shows(&rt, "Paired 12d ago"));
    assert!(rt.find_by_role("button", "Revoke iPhone de Fer").is_ok());
    rt.update(|_, tx| tx.scroll_into_view("revoke-iphone"));
    rt.frame(1.0);
    click(&mut rt, "revoke-iphone");
    let revoke = settings::Command::RevokeDevice {
        id: "iphone".into(),
    };
    assert_eq!(sent(&rt), [Command::Settings(revoke)]);
    assert!(!shows(&rt, "iPhone de Fer"));
    assert!(shows(&rt, "iPad de Fer"));
}

#[test]
fn main_agent_nav_item_is_removed_in_both_languages() {
    for lang in Lang::ALL {
        let mut state = AppState::demo_in(lang);
        open(&mut state, SettingsSection::General);
        let mut rt = Runtime::new(state, app::view, (1440.0, 900.0), Env::new(true, 1.0));
        rt.frame(0.0);
        assert!(rt.find("settings-nav-chief").is_none());
        assert!(!shows(&rt, "Main agent"));
        assert!(!shows(&rt, "Agente principal"));
        assert!(rt.find("default-provider").is_some());
        assert!(rt.find("learning-toggle").is_some());
        assert!(rt.find("learning-provider").is_some());
        assert!(rt.find("learning-model").is_some());
    }
}

#[test]
fn picker_changes_every_part_of_the_bot_avatar() {
    let mut state = AppState::demo();
    state.nav.bots_v2 = true;
    let bot_id = state
        .client
        .state()
        .agents
        .bots()
        .next()
        .unwrap()
        .id
        .clone();
    crate::panel::bots::workspace::open_bot_modal(
        &mut state,
        &bot_id,
        crate::panel::bots::BotModalSection::Identity,
    );
    let mut rt = Runtime::new(state, app::view, (1440.0, 900.0), Env::new(true, 1.0));
    rt.frame(0.0);
    click(&mut rt, "bot-expression-wink");
    click(&mut rt, "bot-shape-petal");
    click(&mut rt, "bot-color-teal");
    let avatar = rt.state.panel.bots.bot_editor.avatar.clone();
    assert_eq!(
        [&*avatar.expression, &*avatar.shape, &*avatar.color],
        ["wink", "petal", "#a3e0df"]
    );
    click(&mut rt, "bot-color-custom");
    assert!(rt.find("bot-color-picker").is_some());
}

#[test]
fn learning_model_follows_its_provider_and_the_switch_disables_both() {
    let mut rt = at(SettingsSection::General);
    click(&mut rt, "learning-provider");
    click(&mut rt, "learning-provider-opencode");
    let learning = settings(&rt).chief.self_learning.clone();
    assert_eq!(learning.provider, "opencode");
    assert_eq!(learning.model, "fireworks-ai/deepseek-v4-flash");

    click(&mut rt, "learning-toggle");
    assert!(!settings(&rt).chief.self_learning.enabled);
    let _ = rt.try_click("learning-model");
    rt.frame(STEP.into());
    assert!(rt.state.settings.open_popover.is_none());

    for (lang, expected_toggle, expected_about) in [
        (
            Lang::En,
            "Self-learning for all bots",
            "Applies globally to all bots.",
        ),
        (
            Lang::Es,
            "Autoaprendizaje para todos los bots",
            "Se aplica globalmente a todos los bots.",
        ),
    ] {
        let rt = at_in(SettingsSection::General, lang);
        let toggle = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("learning-toggle"))
            .expect("learning-toggle");
        assert_eq!(toggle.label.as_deref(), Some(expected_toggle));
        assert!(
            rt.elements()
                .into_iter()
                .filter_map(|e| e.text)
                .any(|t| t.contains(expected_about)),
            "missing global self-learning copy in {lang:?}"
        );
    }
}

#[test]
fn enabling_learning_fills_blank_provider_and_replaces_stale_model() {
    let mut rt = at(SettingsSection::General);
    receive(&mut rt, |state| {
        state.settings.chief.self_learning.enabled = false;
        state.settings.chief.self_learning.provider.clear();
        state.settings.chief.self_learning.model = "stale-nonexistent-model".into();
    });
    click(&mut rt, "learning-toggle");
    let learning = &settings(&rt).chief.self_learning;
    assert!(learning.enabled);
    assert!(!learning.provider.is_empty());
    assert!(!learning.model.is_empty());
    assert_ne!(learning.model, "stale-nonexistent-model");
}

#[test]
fn typed_text_is_kept_until_saved_and_blank_names_are_ignored() {
    let mut rt = at(SettingsSection::Projects);
    click(&mut rt, "project-name");
    press(&mut rt, Key::Text("X".into()));
    assert!(
        rt.state.settings.drafts[&Field::Name]
            .edit
            .text
            .contains('X')
    );
    assert!(sent(&rt).is_empty());
    click(&mut rt, "project-save");
    assert!(settings(&rt).projects[0].name.contains('X'));

    replace(&mut rt, Field::Name, " ");
    click(&mut rt, "settings-nav-general");
    assert!(settings(&rt).projects[0].name.contains('X'));
    assert_eq!(sent(&rt).len(), 1);
}

#[test]
fn leaving_from_the_topbar_saves_the_typed_name() {
    for button in ["topbar-settings", "topbar-journeys"] {
        let mut rt = at(SettingsSection::Projects);
        click(&mut rt, "project-name");
        press(&mut rt, Key::Text("Nova".into()));
        click(&mut rt, button);
        assert_eq!(rt.state.nav.settings, None, "{button}");
        let [Command::Settings(settings::Command::UpsertProject(project))] = sent(&rt) else {
            panic!("{button}: {:?}", sent(&rt));
        };
        assert!(project.name.contains("Nova"), "{button}: {}", project.name);
    }
}

#[test]
fn project_edits_are_saved_and_a_bad_path_is_refused() {
    let mut rt = at(SettingsSection::Projects);
    click(&mut rt, "project-row-shield");
    replace(&mut rt, Field::Instructions, "Nuevas reglas");
    replace(&mut rt, Field::Path, "shield");
    click(&mut rt, "project-save");
    assert!(sent(&rt).is_empty());
    assert!(shows(&rt, "The path must start with / or ~/"));

    replace(&mut rt, Field::Path, "~/src/shield");
    click(&mut rt, "project-save");
    let settings = settings(&rt).clone();
    let project = settings.projects.iter().find(|p| p.id == "shield").unwrap();
    assert_eq!(project.instructions, "Nuevas reglas");
    assert_eq!(project.path, "~/src/shield");
    assert_eq!(settings.projects.len(), 10);
}

fn fill_project(rt: &mut Runtime<AppState>, path: &str) {
    click(rt, "project-add");
    press(rt, Key::Text("Tienda".into()));
    replace(rt, Field::Path, path);
}

#[test]
fn a_project_exists_only_with_a_name_and_a_folder() {
    let mut rt = at(SettingsSection::Projects);
    click(&mut rt, "project-add");
    assert!(focused(&rt).contains("project-form"));
    click(&mut rt, "project-create");
    assert!(shows(&rt, "Enter a name"));
    click(&mut rt, "project-name");
    press(&mut rt, Key::Text("Tienda".into()));
    press(&mut rt, Key::Enter);
    assert!(shows(&rt, "The path must start with / or ~/"));
    assert!(sent(&rt).is_empty() && rt.find("project-form").is_some());

    replace(&mut rt, Field::Path, " ~/code/tienda/ ");
    click(&mut rt, "project-create");
    let project = settings::Project {
        id: "tienda".into(),
        name: "Tienda".into(),
        path: "~/code/tienda/".into(),
        instructions: texts::PROJECT_TEMPLATE.get(Lang::En).into(),
    };
    assert_eq!(settings(&rt).projects[10], project);
    let add = settings::Command::UpsertProject(project);
    assert_eq!(sent(&rt), [Command::Settings(add)]);
    assert!(rt.find("project-editor-tienda").is_some());
}

#[test]
fn leaving_a_new_project_leaves_nothing_behind() {
    let ways = [
        "Escape",
        "project-cancel",
        "project-row-shield",
        "settings-nav-general",
        "settings-close",
    ];
    for way in ways {
        let mut rt = at(SettingsSection::Projects);
        fill_project(&mut rt, "~/code/tienda");
        if way == "Escape" {
            press(&mut rt, Key::Escape);
            rt.frame(STEP.into());
            assert!(focused(&rt).ends_with("project-add"));
        } else {
            click(&mut rt, way);
        }
        assert!(rt.find("project-form").is_none(), "{way}");
        assert!(rt.state.settings.drafts.is_empty(), "{way}");
        rt.update(|s, _| open(s, SettingsSection::Projects));
        rt.frame(STEP.into());
        click(&mut rt, "project-add");
        assert_eq!(edit(&rt.state, Field::Name).text, "", "{way}");
        assert_eq!(edit(&rt.state, Field::Path).text, "", "{way}");
        assert!(sent(&rt).is_empty(), "{way}");
        assert_eq!(settings(&rt).projects.len(), 10);
    }
}

#[test]
fn the_first_screen_still_says_how_to_start_after_leaving_a_new_project() {
    let mut state = AppState::demo();
    state.nav.bots_v2 = false;
    state.client = Client::offline(mh_fixtures::first_start());
    let mut rt = Runtime::new(state, app::view, (1440.0, 900.0), Env::new(true, 1.0));
    rt.frame(0.0);
    click(&mut rt, "welcome-add-project");
    fill_project(&mut rt, "~/code/tienda");
    press(&mut rt, Key::Escape);
    press(&mut rt, Key::Escape);
    assert_eq!(rt.state.nav.settings, None);
    assert!(rt.find("welcome-add-project").is_some());
    assert!(settings(&rt).projects.is_empty() && sent(&rt).is_empty());
}

#[test]
fn a_new_project_takes_a_free_tag_from_its_folder() {
    for (path, tag) in [
        ("~/code/tienda", "tienda"),
        ("/srv/shield", "shield-2"),
        ("~/code/diseño", "project"),
    ] {
        let mut rt = at(SettingsSection::Projects);
        fill_project(&mut rt, path);
        click(&mut rt, "project-create");
        assert_eq!(settings(&rt).projects[10].id, tag);
        assert_eq!(settings(&rt).projects[10].path, path);
    }
}

fn upsert_project(project: settings::Project) -> Command {
    Command::Settings(settings::Command::UpsertProject(project))
}

fn create_project(rt: &mut Runtime<AppState>) -> Command {
    fill_project(rt, "~/code/tienda");
    click(rt, "project-create");
    sent(rt).last().unwrap().clone()
}

fn refuse_project(rt: &mut Runtime<AppState>, refused: Command) {
    receive(rt, |state| {
        state.settings.projects.retain(|p| p.id != "tienda");
    });
    reject(rt, refused);
    rt.frame(STEP.into());
}

fn project_fields(rt: &Runtime<AppState>) -> [String; 2] {
    [Field::Name, Field::Path].map(|field| edit(&rt.state, field).text.clone())
}

#[test]
fn a_refused_project_comes_back_as_it_was_typed() {
    let mut rt = at(SettingsSection::Projects);
    let refused = create_project(&mut rt);
    click(&mut rt, "project-instructions");
    refuse_project(&mut rt, refused);
    assert_eq!(project_fields(&rt), ["Tienda", "~/code/tienda"]);
    assert!(focused(&rt).contains("project-form"));

    click(&mut rt, "project-cancel");
    assert!(rt.find("project-editor-kinal-web").is_some());
    assert!(sent(&rt).is_empty());
}

#[test]
fn a_refused_project_waits_for_the_owner_in_projects() {
    let mut rt = at(SettingsSection::Projects);
    let refused = create_project(&mut rt);
    click(&mut rt, "settings-nav-general");
    refuse_project(&mut rt, refused);
    click(&mut rt, "settings-nav-providers");
    press(&mut rt, Key::Escape);
    assert_eq!(rt.state.nav.settings, None);
    rt.update(|s, _| open(s, SettingsSection::Projects));
    rt.frame(STEP.into());
    assert!(rt.find("project-form").is_some());
    assert_eq!(project_fields(&rt), ["Tienda", "~/code/tienda"]);
    assert!(sent(&rt).is_empty());
}

#[test]
fn a_refusal_never_fills_the_form_of_another_project() {
    let mut rt = at(SettingsSection::Projects);
    let refused = create_project(&mut rt);
    click(&mut rt, "project-add");
    refuse_project(&mut rt, refused);
    assert_eq!(project_fields(&rt), ["", ""]);

    let mut moved = settings(&rt).projects[3].clone();
    moved.path = "~/gone".into();
    reject(&mut rt, upsert_project(moved));
    assert_eq!(project_fields(&rt), ["", ""]);
}

#[test]
fn a_refused_edit_is_sent_again_only_by_hand() {
    let mut rt = at(SettingsSection::Projects);
    click(&mut rt, "project-row-shield");
    let mut moved = settings(&rt).projects[3].clone();
    moved.path = "~/gone".into();
    reject(&mut rt, upsert_project(moved.clone()));
    assert_eq!(project_fields(&rt), ["Shield", "~/gone"]);
    click(&mut rt, "settings-nav-general");
    click(&mut rt, "settings-nav-projects");
    assert_eq!(project_fields(&rt), ["Shield", "~/gone"]);
    assert!(sent(&rt).is_empty());
    click(&mut rt, "project-save");
    assert_eq!(sent(&rt), [upsert_project(moved)]);
}

#[test]
fn removing_a_project_asks_first_and_says_what_stays() {
    let mut rt = at(SettingsSection::Projects);
    let first = settings(&rt).projects[0].clone();
    click(&mut rt, "project-row-shield");
    replace(&mut rt, Field::Instructions, "Solo para Shield");
    let folder = "Its instructions are deleted here. The folder on disk is not touched.";
    let agents = "Its agents stay in the panel and can finish, without these instructions.";
    for outcome in [format!("{folder} {agents}"), folder.into()] {
        click(&mut rt, "project-remove");
        assert!(shows(&rt, "Remove Shield?") && shows(&rt, &outcome));
        assert!(focused(&rt).ends_with("project-remove-cancel"));
        press(&mut rt, Key::Escape);
        assert!(!shows(&rt, "Remove Shield?") && sent(&rt).is_empty());
        assert!(rt.find("project-editor-shield").is_some());
        receive(&mut rt, |state| {
            state.agents.agents.retain(|agent| agent.folder != "shield");
        });
    }
    click(&mut rt, "project-remove");
    click(&mut rt, "project-remove-confirm");
    click(&mut rt, "settings-nav-general");
    let remove = settings::Command::RemoveProject {
        id: "shield".into(),
    };
    assert_eq!(sent(&rt), [Command::Settings(remove)]);
    assert_eq!(settings(&rt).projects[0], first);
}

#[test]
fn default_provider_sets_provider_model_and_effort() {
    let mut rt = at(SettingsSection::General);
    click(&mut rt, "default-provider");
    click(&mut rt, "default-model-claude-sonnet-4.6");
    assert_eq!(
        settings(&rt).providers[0].default_model,
        "claude-sonnet-4.6"
    );

    click(&mut rt, "default-effort-max");
    assert_eq!(settings(&rt).chief.effort, "max");
    assert_eq!(settings(&rt).providers[0].default_effort, "max");

    click(&mut rt, "default-provider-google");
    assert_eq!(settings(&rt).chief.provider, "google");
}

#[test]
fn providers_screen_explains_without_selections() {
    let rt = at(SettingsSection::Providers);
    assert!(rt.find("model-anthropic").is_none());
    assert!(rt.find("model-google").is_none());
    assert!(shows(&rt, "Anthropic"));
    assert!(shows(&rt, "Google"));
}

#[test]
fn providers_screen_shows_localized_unavailable_reasons() {
    use mh_protocol::providers::{Provider, UnavailableCode, UnavailableReason};

    let test_provider = |id: &str, label: &str, reason: UnavailableReason| Provider {
        id: id.into(),
        label: label.into(),
        available: false,
        models: Vec::new(),
        model_names: Default::default(),
        efforts: Vec::new(),
        model_efforts: Default::default(),
        commands: Vec::new(),
        usage: None,
        unavailable_reason: Some(Box::new(reason)),
    };

    for (lang, expected, statuses) in [
        (
            Lang::En,
            [
                (
                    "provider-unavailable-reason-openai",
                    "Not yet supported: its CLI cannot apply session rules yet",
                ),
                (
                    "provider-unavailable-reason-opencode",
                    "CLI is not installed on the daemon machine",
                ),
                (
                    "provider-unavailable-reason-zcode",
                    "CLI v0.115.0 is too old; needs v0.118.5 or newer",
                ),
                (
                    "provider-unavailable-reason-disabled-test",
                    "Turned off in Settings",
                ),
                (
                    "provider-unavailable-reason-signin-test",
                    "Sign in with its CLI to use this provider",
                ),
                (
                    "provider-unavailable-reason-refused-test",
                    "Provider refused the request: quota exceeded",
                ),
            ],
            ["Disabled", "Not installed", "Unavailable"],
        ),
        (
            Lang::Es,
            [
                (
                    "provider-unavailable-reason-openai",
                    "Aún no compatible: su CLI todavía no acepta las reglas de sesión",
                ),
                (
                    "provider-unavailable-reason-opencode",
                    "La CLI no está instalada en la máquina del daemon",
                ),
                (
                    "provider-unavailable-reason-zcode",
                    "La CLI v0.115.0 es muy antigua; requiere v0.118.5 o superior",
                ),
                (
                    "provider-unavailable-reason-disabled-test",
                    "Desactivado en Configuración",
                ),
                (
                    "provider-unavailable-reason-signin-test",
                    "Inicia sesión en su CLI para usar este proveedor",
                ),
                (
                    "provider-unavailable-reason-refused-test",
                    "El proveedor rechazó la petición: quota exceeded",
                ),
            ],
            ["Desactivado", "No instalado", "No disponible"],
        ),
    ] {
        let mut state = AppState::demo_in(lang);
        state.edit_offline(|ws| {
            for p in &mut ws.providers.providers {
                match p.id.as_str() {
                    "anthropic" => {
                        // Even if a stale reason is present, an available provider must not show it.
                        p.available = true;
                        p.unavailable_reason =
                            Some(Box::new(UnavailableReason::new(UnavailableCode::Failed)));
                    }
                    "openai" => {
                        p.available = false;
                        p.models.clear();
                        p.usage = None;
                        p.unavailable_reason = Some(Box::new(UnavailableReason::new(
                            UnavailableCode::NotSupported,
                        )));
                    }
                    "opencode" => {
                        p.available = false;
                        p.models.clear();
                        p.usage = None;
                        p.unavailable_reason = Some(Box::new(UnavailableReason::new(
                            UnavailableCode::NotInstalled,
                        )));
                    }
                    "zcode" => {
                        p.available = false;
                        p.models.clear();
                        p.usage = None;
                        p.unavailable_reason =
                            Some(Box::new(UnavailableReason::old_cli("0.115.0", "0.118.5")));
                    }
                    _ => {}
                }
            }
            ws.providers.providers.push(test_provider(
                "disabled-test",
                "Disabled Provider",
                UnavailableReason::new(UnavailableCode::Disabled),
            ));
            ws.providers.providers.push(test_provider(
                "signin-test",
                "SignIn Provider",
                UnavailableReason::new(UnavailableCode::SignInRequired),
            ));
            ws.providers.providers.push(test_provider(
                "refused-test",
                "Refused Provider",
                UnavailableReason::with_message(UnavailableCode::Refused, "quota exceeded"),
            ));
        });
        open(&mut state, SettingsSection::Providers);
        let mut rt = Runtime::new(state, app::view, (1440.0, 900.0), Env::new(true, 1.0));
        rt.frame(0.0);

        let elements = rt.elements();
        assert!(
            elements
                .iter()
                .all(|e| e.exiting
                    || e.key.as_deref() != Some("provider-unavailable-reason-anthropic")),
            "available provider should not render unavailable reason ({lang:?})"
        );
        for status in statuses {
            assert!(
                elements
                    .iter()
                    .any(|e| !e.exiting && e.text.as_deref() == Some(status)),
                "missing status {status:?} ({lang:?})"
            );
        }
        for (key, want) in expected {
            let shown = elements
                .iter()
                .find(|e| !e.exiting && e.key.as_deref() == Some(key))
                .and_then(|e| e.text.as_deref());
            assert_eq!(shown, Some(want), "{key} ({lang:?})");
            assert!(
                !want.to_lowercase().contains("acp"),
                "reason must not mention ACP: {want:?}"
            );
        }
    }

    let all_reasons = [
        UnavailableReason::new(UnavailableCode::Disabled),
        UnavailableReason::new(UnavailableCode::NotSupported),
        UnavailableReason::new(UnavailableCode::NotInstalled),
        UnavailableReason::new(UnavailableCode::InvalidCommand),
        UnavailableReason::new(UnavailableCode::CustomCommand),
        UnavailableReason::new(UnavailableCode::OldCli),
        UnavailableReason::old_cli("0.115.0", "0.118.5"),
        UnavailableReason::new(UnavailableCode::SignInRequired),
        UnavailableReason::new(UnavailableCode::TimedOut),
        UnavailableReason::new(UnavailableCode::NoModels),
        UnavailableReason::new(UnavailableCode::StartFailed),
        UnavailableReason::new(UnavailableCode::RulesFailed),
        UnavailableReason::new(UnavailableCode::Refused),
        UnavailableReason::with_message(UnavailableCode::Refused, "rate limited"),
        UnavailableReason::new(UnavailableCode::Failed),
        UnavailableReason::with_message(UnavailableCode::Failed, "unexpected exit"),
        UnavailableReason::new(UnavailableCode::Unknown),
        UnavailableReason::with_message(UnavailableCode::Unknown, "temporary issue"),
    ];
    for lang in Lang::ALL {
        for reason in &all_reasons {
            let status = texts::provider_unavailable_status(lang, Some(reason));
            let text = texts::provider_unavailable_reason(lang, reason);
            assert!(!status.to_lowercase().contains("acp"), "{status:?}");
            assert!(!text.to_lowercase().contains("acp"), "{text:?}");
        }
        let fallback_status = texts::provider_unavailable_status(lang, None);
        assert!(
            !fallback_status.to_lowercase().contains("acp"),
            "{fallback_status:?}"
        );
    }
}

#[test]
fn providers_screen_deduplicates_legacy_fireworks_and_opencode() {
    let mut state = AppState::demo();
    state.edit_offline(|ws| {
        ws.providers
            .providers
            .push(mh_protocol::providers::Provider {
                id: "fireworks".into(),
                label: "Fireworks".into(),
                available: false,
                models: Vec::new(),
                model_names: Default::default(),
                efforts: Vec::new(),
                model_efforts: Default::default(),
                commands: Vec::new(),
                usage: None,
                unavailable_reason: None,
            });
    });
    open(&mut state, SettingsSection::Providers);
    let mut rt = Runtime::new(state, app::view, (1440.0, 900.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let opencode_rows = rt
        .elements()
        .into_iter()
        .filter(|e| !e.exiting && e.text.as_deref() == Some("OpenCode"))
        .count();
    assert_eq!(opencode_rows, 1);
}

#[test]
fn general_compaction_switch_and_threshold_are_sent() {
    let mut rt = at(SettingsSection::General);
    let initial_rules = settings(&rt).rules.clone();
    assert!(rt.find("settings-nav-rules").is_none());
    assert!(rt.find("skill-toggle").is_none());
    assert!(rt.find("skill-path").is_none());
    assert!(rt.find("rules-text").is_none());
    assert!(rt.find("rules-override-local-toggle").is_none());
    assert!(rt.find("compact-toggle").is_some());
    assert!(rt.find("compact-threshold").is_some());
    click(&mut rt, "compact-toggle");
    click(&mut rt, "compact-90");
    let rules = settings(&rt).rules.clone();
    assert!(!rules.auto_compact);
    assert_eq!(rules.compact_threshold_pct, 90);
    assert_eq!(rules.text, initial_rules.text);
    assert_eq!(
        rules.override_local_setup,
        initial_rules.override_local_setup
    );
    assert_eq!(rules.skill_enabled, initial_rules.skill_enabled);
    assert_eq!(rules.skill_path, initial_rules.skill_path);
}

#[test]
fn general_section_localizes_compaction_and_omits_legacy_rules_nav() {
    for (lang, expected, forbidden) in [
        (
            Lang::En,
            &["General", "Auto-compaction", "Context threshold"][..],
            &[
                "Rules",
                "Rules and skill",
                "Work rules",
                "Override local setup",
                "Main skill",
                "Skill path",
            ][..],
        ),
        (
            Lang::Es,
            &["General", "Auto-compactación", "Umbral de contexto"][..],
            &[
                "Reglas",
                "Reglas y skill",
                "Reglas de trabajo",
                "Sobrescribir configuración local",
                "Skill principal",
                "Ruta de la skill",
            ][..],
        ),
    ] {
        let mut state = AppState::demo_in(lang);
        open(&mut state, SettingsSection::General);
        let mut rt = Runtime::new(state, app::view, (1440.0, 900.0), Env::new(true, 1.0));
        rt.frame(0.0);
        for text in expected {
            assert!(shows(&rt, text), "{lang:?} should show {text:?}");
        }
        for text in forbidden {
            assert!(!shows(&rt, text), "{lang:?} should not show {text:?}");
        }
        assert!(rt.find("settings-nav-rules").is_none());
        assert!(rt.find("compact-toggle").is_some());
        for pct in [70, 75, 80, 85, 90] {
            assert!(rt.find(&format!("compact-{pct}")).is_some());
        }
    }
}

#[test]
fn connectors_filter_by_text_and_by_state() {
    let mut rt = at(SettingsSection::Connectors);
    assert!(shows(&rt, "10 servers"));
    click(&mut rt, "connectors-active");
    assert!(shows(&rt, "4 servers"));
    click(&mut rt, "connector-search");
    press(&mut rt, Key::Text("slack_read".into()));
    assert!(shows(&rt, "1 server"));
    press(&mut rt, Key::Text("zzz".into()));
    assert!(shows(&rt, "No servers match"));
}

#[test]
fn the_endpoint_is_copied() {
    let mut rt = at(SettingsSection::Connectors);
    click(&mut rt, "mcp-endpoint");
    assert_eq!(
        rt.take_copy_request().as_deref(),
        Some("http://127.0.0.1:8080/mcp")
    );
    assert!(shows(&rt, "Endpoint copied"));
}

fn receive(rt: &mut Runtime<AppState>, change: impl FnOnce(&mut WorkspaceState)) {
    let mut state = rt.state.client.state().clone();
    change(&mut state);
    rt.state.client = Client::offline(state);
    rt.update(|s, tx| {
        poll(s, &[], tx.clock(), tx);
    });
    rt.frame(STEP.into());
    rt.frame(STEP.into());
}

#[test]
fn a_window_that_already_reset_shows_only_its_length() {
    let expected = [
        ("5-hour", "Weekly", "Gemini · 5-hour", "resets"),
        ("5 horas", "Semanal", "Gemini · 5 horas", "reinicia"),
    ];
    for (lang, (five_hour, weekly, gemini_five_hour, reset_word)) in
        Lang::ALL.into_iter().zip(expected)
    {
        let mut state = AppState::demo_in(lang);
        let now = state.frozen_now.unwrap();
        state.edit_offline(|state| {
            let usage = state.providers.providers[0].usage.as_mut().unwrap();
            usage.resets_at = Some(now - 1);
            usage.windows[0].resets_at = Some(now - 1);
        });
        open(&mut state, SettingsSection::Providers);
        let mut rt = Runtime::new(state, app::view, (1440.0, 900.0), Env::new(true, 1.0));
        rt.frame(0.0);

        assert!(rt.find("provider-usage-anthropic").is_some());
        assert!(rt.find("provider-usage-bar-anthropic-0").is_some());
        assert!(rt.find("provider-usage-bar-anthropic-1").is_some());
        assert!(rt.find("provider-usage-google").is_some());

        let bar0_texts: Vec<String> = rt
            .elements()
            .into_iter()
            .filter(|e| e.path.contains("/provider-usage-bar-anthropic-0/"))
            .filter_map(|e| e.text)
            .collect();
        assert!(bar0_texts.iter().any(|t| t == five_hour), "{bar0_texts:?}");
        assert!(bar0_texts.iter().any(|t| t == "68%"), "{bar0_texts:?}");
        assert!(
            !bar0_texts
                .iter()
                .any(|t| t.to_ascii_lowercase().contains(reset_word)),
            "reset note should be omitted after reset: {bar0_texts:?}"
        );

        let bar1_texts: Vec<String> = rt
            .elements()
            .into_iter()
            .filter(|e| e.path.contains("/provider-usage-bar-anthropic-1/"))
            .filter_map(|e| e.text)
            .collect();
        assert!(bar1_texts.iter().any(|t| t == weekly), "{bar1_texts:?}");
        assert!(bar1_texts.iter().any(|t| t == "34%"), "{bar1_texts:?}");
        assert!(
            bar1_texts
                .iter()
                .any(|t| t.to_ascii_lowercase().contains(reset_word)),
            "future window should display reset note: {bar1_texts:?}"
        );

        let google_texts: Vec<String> = rt
            .elements()
            .into_iter()
            .filter(|e| e.path.contains("/provider-usage-google/"))
            .filter_map(|e| e.text)
            .collect();
        assert!(
            google_texts.iter().any(|t| t == gemini_five_hour),
            "{google_texts:?}"
        );
        assert!(google_texts.iter().any(|t| t == "42%"), "{google_texts:?}");
    }
}

#[test]
fn providers_usage_bars_scale_fill_proportionally_to_track_width() {
    let rt = at(SettingsSection::Providers);
    let bars: Vec<_> = rt
        .elements()
        .into_iter()
        .filter(|e| {
            e.path.contains("/provider-usage-bar-anthropic-0/")
                && (e.rect[3] - 4.0).abs() < 0.5
                && e.rect[2] > 0.0
        })
        .collect();
    let track_w = bars.iter().map(|e| e.rect[2]).fold(0.0_f32, f32::max);
    assert!(
        track_w > 200.0,
        "expected wide usage bar track, got {track_w}"
    );
    let fill_w = bars
        .iter()
        .find(|e| e.rect[2] < track_w - 1.0 && (e.rect[2] / track_w - 0.68).abs() < 0.03)
        .map(|e| e.rect[2]);
    assert!(
        fill_w.is_some(),
        "expected ~68% fill bar inside track {track_w}, saw {:?}",
        bars.iter().map(|e| e.rect).collect::<Vec<_>>()
    );
}

#[test]
fn machines_tab_lists_daemon_and_clients_and_projects_opens_folder_modal() {
    let mut rt = at(SettingsSection::Machines);
    let text: String = rt
        .elements()
        .into_iter()
        .filter_map(|e| e.text)
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        text.contains("Daemon host") && text.contains("Connected clients"),
        "{text}"
    );

    click(&mut rt, "settings-nav-projects");
    click(&mut rt, "project-path-browse");
    assert!(rt.state.settings.folder_browser.open);
    assert!(rt.find("project-folder-modal").is_some());
    press(&mut rt, Key::Escape);
    assert!(!rt.state.settings.folder_browser.open);
    assert_eq!(rt.state.nav.settings, Some(SettingsSection::Projects));
}

#[test]
fn connecting_a_server_opens_the_vendor_page_once() {
    let mut rt = at(SettingsSection::Connectors);
    click(&mut rt, "connect-linear");
    assert!(servers(&rt)[2].connected);
    assert_eq!(rt.state.settings.awaiting.len(), 1);

    let needs_permission = |state: &mut WorkspaceState| {
        let linear = &mut state.connectors.servers[2];
        linear.connected = false;
        linear.authorization_url = Some("https://linear.example/authorize".into());
    };
    receive(&mut rt, needs_permission);
    assert_eq!(rt.take_url_requests(), ["https://linear.example/authorize"]);
    assert!(shows(&rt, "Authorize"));
    assert!(shows(&rt, "Authorize access in your browser"));

    click(&mut rt, "manage-slack");
    click(&mut rt, "connector-back");
    assert!(rt.take_url_requests().is_empty());
    click(&mut rt, "connect-linear");
    assert_eq!(rt.take_url_requests().len(), 1);

    receive(&mut rt, |state| {
        state.connectors.servers[2].connected = true
    });
    assert!(rt.find("manage-linear").is_some());
}

#[test]
fn adding_a_server_needs_a_target() {
    let mut rt = at(SettingsSection::Connectors);
    click(&mut rt, "connect-custom");
    click(&mut rt, "server-submit");
    assert!(rt.find("server-form").is_some());
    click(&mut rt, "server-target");
    press(&mut rt, Key::Text("https://mcp.example.com/mcp".into()));
    press(&mut rt, Key::Enter);
    assert!(rt.find("server-form").is_none());
    assert_eq!(
        sent(&rt),
        [Command::Connectors(connectors::Command::AddServer {
            name: None,
            target: "https://mcp.example.com/mcp".into(),
            credentials: Default::default(),
        })]
    );
    assert!(shows(&rt, "11 servers"));
    assert!(shows(&rt, "Connecting"));

    receive(&mut rt, |state| {
        let mut added = state.connectors.servers[0].clone();
        added.id = "custom-mcp".into();
        added.endpoint = "mcp.example.com/mcp".into();
        state.connectors.servers.push(added);
    });
    assert!(shows(&rt, "11 servers"));
    assert!(!shows(&rt, "Connecting"));
}

#[test]
fn connector_tools_can_all_be_toggled_without_blocks() {
    let mut rt = at(SettingsSection::Connectors);
    click(&mut rt, "manage-slack");
    assert!(tool(&rt, "slack", "slack_send_message_draft"));
    assert!(tool(&rt, "slack", "slack_send_message"));
    assert!(!tool(&rt, "slack", "slack_schedule_message"));

    click(&mut rt, "tool-slack_schedule_message");
    assert!(tool(&rt, "slack", "slack_schedule_message"));
    click(&mut rt, "tool-slack_schedule_message");
    assert!(!tool(&rt, "slack", "slack_schedule_message"));

    click(&mut rt, "tool-slack_send_message");
    assert!(!tool(&rt, "slack", "slack_send_message"));
    click(&mut rt, "tool-slack_send_message");
    assert!(tool(&rt, "slack", "slack_send_message"));

    click(&mut rt, "tool-slack_read_channel");
    assert!(!tool(&rt, "slack", "slack_read_channel"));
    click(&mut rt, "tool-slack_read_channel");
    assert!(tool(&rt, "slack", "slack_read_channel"));
    assert!(!shows(&rt, "Blocked at the gateway"));
    click(&mut rt, "connector-back");
    assert!(shows(&rt, "4 allowed · 1 disabled") && shows(&rt, "2 tools"));
    click(&mut rt, "manage-slack");

    click(&mut rt, "server-exposed");
    assert!(!servers(&rt)[0].exposed);
}

#[test]
fn a_rejected_change_shows_a_toast_and_stops_waiting() {
    let mut rt = at(SettingsSection::Connectors);
    click(&mut rt, "connect-linear");
    receive(&mut rt, |state| {
        state.connectors.servers[2].connected = false;
    });
    assert!(shows(&rt, "Connecting"));

    let failure = Failure {
        command: Command::Connectors(connectors::Command::Connect {
            server: "linear".into(),
            credentials: Default::default(),
        }),
        problem: Problem::Refused("Linear no responde".into()),
    };
    rt.update(|s, tx| app::report_failure(s, failure, tx));
    rt.frame(STEP.into());
    assert!(shows(
        &rt,
        "The action could not be completed: Linear no responde"
    ));
    assert!(!shows(&rt, "Connecting"));
    assert!(rt.find_by_role("button", "Connect Linear").is_ok());
}

fn reject(rt: &mut Runtime<AppState>, command: Command) {
    let failure = Failure {
        command,
        problem: Problem::Refused("sin espacio".into()),
    };
    rt.update(|s, tx| app::report_failure(s, failure, tx));
    rt.frame(STEP.into());
}

#[test]
fn a_rejected_change_gives_the_typed_text_back() {
    let mut rt = at(SettingsSection::Connectors);
    click(&mut rt, "connector-add");
    click(&mut rt, "server-target");
    press(&mut rt, Key::Text("npx un-servidor".into()));
    click(&mut rt, "server-submit");
    let added = sent(&rt)[0].clone();
    reject(&mut rt, added);
    assert_eq!(rt.state.settings.server_target.text, "npx un-servidor");
    assert!(rt.find("server-form").is_some());
    assert!(shows(&rt, "10 servers"));
}

#[test]
fn edits_to_a_project_removed_elsewhere_do_not_reach_another_one() {
    let mut rt = at(SettingsSection::Projects);
    let first = settings(&rt).projects[0].clone();
    click(&mut rt, "project-row-shield");
    replace(&mut rt, Field::Instructions, "Solo para Shield");
    receive(&mut rt, |state| {
        state.settings.projects.retain(|p| p.id != "shield");
    });
    click(&mut rt, "settings-nav-general");
    assert_eq!(settings(&rt).projects[0], first);
    assert!(sent(&rt).is_empty());
}

#[test]
fn focusing_a_field_does_not_undo_a_change_from_another_device() {
    let mut state = AppState::demo();
    edit_mut(Field::Name)(&mut state);
    let mut changed = state.client.state().clone();
    changed.settings.projects[0].name = "Renombrado".into();
    state.client = Client::offline(changed);
    commit(&mut state);
    assert!(state.client.sent().is_empty());
    assert_eq!(edit(&state, Field::Name).text, "Renombrado");
}

#[test]
fn a_blank_name_is_not_reported_as_saved() {
    let mut rt = at(SettingsSection::Projects);
    replace(&mut rt, Field::Name, "  ");
    click(&mut rt, "project-save");
    assert!(shows(&rt, "Enter a name"));
    assert!(sent(&rt).is_empty());
}

fn type_into(rt: &mut Runtime<AppState>, key: &str, text: &str) {
    click(rt, key);
    press(rt, Key::Text(text.into()));
}

fn client() -> Vec<Credential> {
    vec![Credential::ClientId, Credential::ClientSecret]
}

fn needs(rt: &mut Runtime<AppState>, missing: Vec<Credential>) {
    receive(rt, |state| state.connectors.servers[2].missing = missing);
}

fn answer(rt: &mut Runtime<AppState>, change: impl FnOnce(&mut Server)) {
    let mut linear = servers(rt)[2].clone();
    linear.connected = false;
    change(&mut linear);
    upsert(rt, linear);
}

fn upsert(rt: &mut Runtime<AppState>, server: Server) {
    let event = Event::Connectors(connectors::Event::ServerUpserted(server));
    rt.state.edit_offline(|state| state.apply(&event));
    rt.update(|s, tx| {
        poll(s, &[event], tx.clock(), tx);
    });
    rt.frame(STEP.into());
    rt.frame(STEP.into());
}

fn add(rt: &mut Runtime<AppState>, name: &str) {
    click(rt, "connector-add");
    press(rt, Key::Text(format!("https://{name}.example.com/mcp")));
    type_into(rt, "server-name", name);
    press(rt, Key::Enter);
}

fn new_server(rt: &Runtime<AppState>, name: &str) -> Server {
    Server {
        id: name.into(),
        name: name.into(),
        connected: false,
        ..servers(rt)[2].clone()
    }
}

fn connects_with(rt: &Runtime<AppState>) -> &Credentials {
    match sent(rt) {
        [
            Command::Connectors(connectors::Command::Connect {
                server,
                credentials,
            }),
        ] if server == "linear" => credentials,
        other => panic!("{other:?}"),
    }
}

#[test]
fn connecting_asks_for_exactly_what_is_missing() {
    let mut rt = at(SettingsSection::Connectors);
    needs(&mut rt, client());
    assert!(shows(&rt, "Needs details to connect"));
    click(&mut rt, "connect-linear");
    assert!(shows(&rt, "This server needs these details to connect."));
    assert!(rt.find("credential-token").is_none());

    press(&mut rt, Key::Enter);
    assert!(sent(&rt).is_empty());
    press(&mut rt, Key::Text("an-id".into()));
    type_into(&mut rt, "credential-client-secret", "hush");
    assert!(shows(&rt, "an-id"));
    assert!(!rt.accessibility_json().to_string().contains("hush"));

    click(&mut rt, "credentials-submit");
    assert_eq!(
        *connects_with(&rt),
        Credentials {
            client_id: Some("an-id".into()),
            client_secret: Some("hush".into()),
            ..Credentials::default()
        }
    );
    assert!(rt.find("credentials-linear").is_none());
    assert!(rt.find("manage-linear").is_some());
}

#[test]
fn the_client_secret_may_stay_empty_and_a_token_replaces_both() {
    let mut rt = at(SettingsSection::Connectors);
    needs(&mut rt, client());
    click(&mut rt, "connect-linear");
    type_into(&mut rt, "credential-client-id", "an-id");
    press(&mut rt, Key::Enter);
    assert_eq!(connects_with(&rt).client_id.as_deref(), Some("an-id"));
    assert_eq!(connects_with(&rt).client_secret, None);

    let mut rt = at(SettingsSection::Connectors);
    needs(&mut rt, client());
    click(&mut rt, "connect-linear");
    type_into(&mut rt, "credential-client-id", "an-id");
    click(&mut rt, "credentials-other");
    assert!(rt.find("credential-client-id").is_none());
    type_into(&mut rt, "credential-token", "a-token");
    press(&mut rt, Key::Enter);
    let token = Credentials {
        token: Some("a-token".into()),
        ..Credentials::default()
    };
    assert_eq!(*connects_with(&rt), token);
}

#[test]
fn sent_details_are_forgotten_and_refused_ones_are_asked_again() {
    let mut rt = at(SettingsSection::Connectors);
    let key = Credential::Variable("API_KEY".into());
    needs(&mut rt, vec![key.clone()]);
    click(&mut rt, "connect-linear");
    for value in ["wrong", "wrong too"] {
        press(&mut rt, Key::Text(value.into()));
        press(&mut rt, Key::Enter);
        assert_eq!(connects_with(&rt).variables["API_KEY"], value.into());
        let awaited = &rt.state.settings.awaiting[0].command;
        assert!(!awaited.may_hold_secrets());

        answer(&mut rt, |linear| {
            linear.credentials = vec![key.clone()];
            linear.missing = vec![key.clone()];
        });
        assert!(shows(
            &rt,
            "The server refused the saved details. Enter them again, or leave them empty to remove them."
        ));
        assert!(!shows(&rt, "Connecting"));
    }

    click(&mut rt, "credentials-cancel");
    assert!(shows(&rt, "Refused the saved details"));
    click(&mut rt, "connect-linear");
    press(&mut rt, Key::Enter);
    assert_eq!(connects_with(&rt).variables["API_KEY"], "".into());
}

#[test]
fn a_lost_link_ends_the_wait_and_the_new_state_says_what_is_next() {
    let mut rt = at(SettingsSection::Connectors);
    click(&mut rt, "connect-linear");
    let refused = |state: &mut WorkspaceState| {
        let linear = &mut state.connectors.servers[2];
        linear.connected = false;
        (linear.credentials, linear.missing) = (client(), client());
    };
    receive(&mut rt, refused);
    assert!(shows(&rt, "Connecting"));

    rt.state.settings.was_online = true;
    receive(&mut rt, refused);
    assert!(!shows(&rt, "Connecting"));
    assert!(shows(&rt, "Refused the saved details"));
    click(&mut rt, "connect-linear");
    assert!(rt.find("credentials-linear").is_some());
}

#[test]
fn an_empty_answer_removes_a_refused_client_secret() {
    let mut rt = at(SettingsSection::Connectors);
    receive(&mut rt, |state| {
        let linear = &mut state.connectors.servers[2];
        (linear.credentials, linear.missing) = (client(), client());
    });
    click(&mut rt, "connect-linear");
    type_into(&mut rt, "credential-client-id", "an-id");
    press(&mut rt, Key::Enter);
    assert_eq!(connects_with(&rt).client_secret, Some("".into()));
}

#[test]
fn a_server_that_was_not_asked_to_connect_opens_no_form() {
    let mut rt = at(SettingsSection::Connectors);
    answer(&mut rt, |linear| linear.missing = client());
    assert!(rt.find("credentials-linear").is_none());

    click(&mut rt, "connect-linear");
    assert!(rt.find("credentials-linear").is_some());
    press(&mut rt, Key::Escape);
    assert!(rt.find("credentials-linear").is_none());
    assert!(rt.state.nav.settings.is_some());

    click(&mut rt, "connect-linear");
    answer(&mut rt, |linear| linear.connected = true);
    assert!(rt.find("credentials-linear").is_none());
    press(&mut rt, Key::Escape);
    assert!(rt.state.nav.settings.is_none());
}

#[test]
fn a_rejected_connection_with_details_stops_waiting() {
    let mut rt = at(SettingsSection::Connectors);
    needs(&mut rt, client());
    click(&mut rt, "connect-linear");
    type_into(&mut rt, "credential-client-id", "an-id");
    press(&mut rt, Key::Enter);
    let command = sent(&rt)[0].clone();
    receive(&mut rt, |state| {
        state.connectors.servers[2].connected = false;
    });
    assert!(shows(&rt, "Connecting"));
    reject(&mut rt, command);
    assert!(!shows(&rt, "Connecting"));
}

#[test]
fn a_missing_optional_secret_is_not_an_answer_but_can_be_given() {
    let mut rt = at(SettingsSection::Connectors);
    let secret = |linear: &mut Server| linear.missing = vec![Credential::ClientSecret];
    answer(&mut rt, secret);
    assert!(!shows(&rt, "Needs details to connect"));
    click(&mut rt, "connect-linear");
    assert!(rt.find("credential-client-secret").is_some());
    press(&mut rt, Key::Enter);
    answer(&mut rt, secret);
    assert!(rt.find("credentials-linear").is_none());
    assert!(shows(&rt, "Connecting"));

    answer(&mut rt, |linear| {
        secret(linear);
        linear.authorization_url = Some("https://linear.example/authorize".into());
    });
    assert_eq!(rt.take_url_requests(), ["https://linear.example/authorize"]);
    assert!(rt.find("credentials-linear").is_none());
}

#[test]
fn an_answer_does_not_replace_the_form_in_use() {
    let mut rt = at(SettingsSection::Connectors);
    click(&mut rt, "connect-linear");
    receive(&mut rt, |state| {
        state.connectors.servers[2].connected = false;
        state.connectors.servers[3].missing = client();
    });
    click(&mut rt, "connect-jira");
    type_into(&mut rt, "credential-client-id", "an-id");
    answer(&mut rt, |linear| {
        (linear.credentials, linear.missing) = (client(), client());
    });
    assert!(shows(&rt, "Refused the saved details"));
    assert!(rt.find("credentials-jira").is_some() && shows(&rt, "an-id"));

    click(&mut rt, "connectors-active");
    assert!(rt.find("credentials-jira").is_some());
    receive(&mut rt, |state| {
        state.connectors.servers.remove(3);
    });
    press(&mut rt, Key::Escape);
    assert!(rt.state.nav.settings.is_none());
}

#[test]
fn closing_settings_forgets_the_typed_details() {
    let mut rt = at(SettingsSection::Connectors);
    needs(&mut rt, client());
    click(&mut rt, "connect-linear");
    type_into(&mut rt, "credential-client-id", "an-id");
    click(&mut rt, "settings-close");
    rt.update(|s, _| open(s, SettingsSection::Connectors));
    rt.frame(STEP.into());
    click(&mut rt, "connect-linear");
    assert!(rt.find("credential-client-id").is_some());
    assert!(!shows(&rt, "an-id"));
}

#[test]
fn servers_added_together_are_answered_one_by_one() {
    let mut rt = at(SettingsSection::Connectors);
    add(&mut rt, "alpha");
    add(&mut rt, "beta");
    assert!(shows(&rt, "12 servers"));
    let alpha = Server {
        missing: client(),
        ..new_server(&rt, "alpha")
    };
    upsert(&mut rt, alpha);
    assert!(shows(&rt, "12 servers"));
    assert!(shows(&rt, "Connecting"));
    press(&mut rt, Key::Text("an-id".into()));
    assert!(shows(&rt, "an-id"));
    let bottom = |key| {
        let shown = rt.elements();
        let found = shown.iter().find(|e| e.key.as_deref() == Some(key));
        let [_, y, _, height] = found.unwrap().rect;
        y + height
    };
    assert!(bottom("credentials-submit") < bottom("settings"));

    let beta = Server {
        connected: true,
        ..new_server(&rt, "beta")
    };
    upsert(&mut rt, beta);
    assert!(shows(&rt, "12 servers"));
    assert!(!shows(&rt, "Connecting"));
}

#[test]
fn an_error_leaves_the_add_buttons_free() {
    for size in [(1440.0, 900.0), (980.0, 640.0)] {
        for lang in Lang::ALL {
            let mut state = AppState::demo_in(lang);
            open(&mut state, SettingsSection::Connectors);
            let mut rt = Runtime::new(state, app::view, size, Env::new(true, 1.0));
            rt.frame(0.0);
            rt.update(|s, tx| s.notify_error("The server did not answer. ".repeat(3), tx));
            for _ in 0..30 {
                rt.frame(STEP.into());
            }
            click(&mut rt, "connector-add");
            press(&mut rt, Key::Text("uvx postgres-mcp".into()));
            click(&mut rt, "server-submit");
            assert_eq!(sent(&rt).len(), 1, "{size:?} {lang:?}");
        }
    }
}

#[test]
fn a_rejected_server_comes_back_without_closing_another_form() {
    let mut rt = at(SettingsSection::Connectors);
    needs(&mut rt, client());
    click(&mut rt, "connector-add");
    press(&mut rt, Key::Text("https://mcp.example.com/mcp".into()));
    click(&mut rt, "server-credentials-open");
    type_into(&mut rt, "credential-token", "a-token");
    press(&mut rt, Key::Enter);
    let command = sent(&rt)[0].clone();
    click(&mut rt, "connect-linear");
    type_into(&mut rt, "credential-client-id", "an-id");
    reject(&mut rt, command.clone());
    assert!(rt.find("server-form").is_none() && shows(&rt, "an-id"));
    click(&mut rt, "connector-add");
    assert!(shows(&rt, "https://mcp.example.com/mcp"));

    let mut rt = at(SettingsSection::Connectors);
    reject(&mut rt, command);
    assert!(shows(&rt, "https://mcp.example.com/mcp"));
    assert!(rt.find("credential-token").is_some());
    click(&mut rt, "server-submit");
    let resent = &sent(&rt)[0];
    assert!(
        matches!(resent, Command::Connectors(connectors::Command::AddServer { credentials, .. }) if credentials.is_empty())
    );
}

#[test]
fn unfinished_and_repeated_names_are_not_sent() {
    let mut rt = at(SettingsSection::Connectors);
    click(&mut rt, "connector-add");
    press(&mut rt, Key::Text("uvx a-server".into()));
    click(&mut rt, "server-credentials-open");
    for at in 0..2 {
        click(&mut rt, "credential-add-variable");
        press(&mut rt, Key::Text("API_KEY".into()));
        type_into(&mut rt, &format!("credential-value-{at}"), "  ");
        press(&mut rt, Key::Enter);
        assert!(sent(&rt).is_empty());
        press(&mut rt, Key::Text("a-key".into()));
    }
    press(&mut rt, Key::Enter);
    assert!(sent(&rt).is_empty());
    press(&mut rt, Key::Text("_2".into()));
    press(&mut rt, Key::Enter);
    assert_eq!(sent(&rt).len(), 1);
}

#[test]
fn a_new_server_takes_the_details_it_needs() {
    let mut rt = at(SettingsSection::Connectors);
    click(&mut rt, "connector-add");
    press(&mut rt, Key::Text("https://mcp.example.com/mcp".into()));
    click(&mut rt, "server-credentials-open");
    type_into(&mut rt, "credential-token", "a-token");
    type_into(&mut rt, "credential-scopes", "read, write");
    click(&mut rt, "credential-add-variable");
    press(&mut rt, Key::Text("API_KEY".into()));
    press(&mut rt, Key::Enter);
    assert!(sent(&rt).is_empty());
    press(&mut rt, Key::Text("a-key".into()));
    click(&mut rt, "credential-add-header");
    press(&mut rt, Key::Text("X-Team".into()));
    type_into(&mut rt, "credential-value-1", "a-team");
    click(&mut rt, "server-submit");

    let details = Credentials {
        token: Some("a-token".into()),
        variables: [("API_KEY".into(), "a-key".into())].into(),
        headers: [("X-Team".into(), "a-team".into())].into(),
        scopes: Some(vec!["read".into(), "write".into()]),
        ..Credentials::default()
    };
    assert_eq!(
        sent(&rt),
        [Command::Connectors(connectors::Command::AddServer {
            name: None,
            target: "https://mcp.example.com/mcp".into(),
            credentials: details,
        })]
    );
    let awaited = &rt.state.settings.awaiting[0].command;
    let connectors::Command::AddServer { credentials, .. } = awaited else {
        panic!("{awaited:?}");
    };
    assert!(credentials.is_empty());
}

fn choose(rt: &mut Runtime<AppState>, server: &str, option: &str) {
    click(rt, &format!("server-menu-{server}"));
    rt.frame(STEP.into());
    click(rt, option);
    rt.frame(STEP.into());
}

fn waits_for_login(rt: &mut Runtime<AppState>) {
    receive(rt, |state| {
        let linear = &mut state.connectors.servers[2];
        linear.credentials = vec![Credential::ClientId];
        linear.authorization_url = Some(OLD_PAGE.into());
    });
}

const OLD_PAGE: &str = "https://linear.example/authorize?client_id=wrong";
const NEW_PAGE: &str = "https://linear.example/authorize?client_id=right";

#[test]
fn only_the_details_that_were_typed_are_sent() {
    let mut rt = at(SettingsSection::Connectors);
    choose(&mut rt, "github", "server-change");
    assert!(shows(
        &rt,
        "Only what you type changes. The rest stays as you saved it."
    ));
    assert!(rt.find("credentials-other").is_none());
    press(&mut rt, Key::Enter);
    assert!(sent(&rt).is_empty());

    press(&mut rt, Key::Text("another-id".into()));
    press(&mut rt, Key::Enter);
    let credentials = Credentials {
        client_id: Some("another-id".into()),
        ..Credentials::default()
    };
    let connect = connectors::Command::Connect {
        server: "github".into(),
        credentials,
    };
    assert_eq!(sent(&rt), [Command::Connectors(connect)]);
    assert!(rt.find("credentials-github").is_none());
}

#[test]
fn details_can_change_while_the_row_waits_for_the_login() {
    let mut rt = at(SettingsSection::Connectors);
    waits_for_login(&mut rt);
    choose(&mut rt, "linear", "server-change");
    press(&mut rt, Key::Text("right".into()));
    type_into(&mut rt, "credential-client-secret", "hush");
    press(&mut rt, Key::Enter);
    let given = connects_with(&rt);
    assert_eq!(given.client_id.as_deref(), Some("right"));
    assert_eq!(given.client_secret, Some("hush".into()));

    click(&mut rt, "server-menu-linear");
    assert!(rt.find("server-disconnect").is_some());
    assert!(rt.find("server-change").is_none());

    let login = |page: &str| {
        let page = page.to_string();
        move |linear: &mut Server| linear.authorization_url = Some(page)
    };
    answer(&mut rt, login(OLD_PAGE));
    assert!(rt.take_url_requests().is_empty());
    assert!(rt.find_by_role("button", "Authorize Linear").is_err());
    answer(&mut rt, login(NEW_PAGE));
    assert_eq!(rt.take_url_requests().len(), 1);
    assert!(rt.find_by_role("button", "Authorize Linear").is_ok());
}

#[test]
fn a_connected_server_with_new_details_opens_its_login() {
    let mut rt = at(SettingsSection::Connectors);
    choose(&mut rt, "github", "server-change");
    press(&mut rt, Key::Text("another-id".into()));
    press(&mut rt, Key::Enter);
    let mut github = servers(&rt)[1].clone();
    upsert(&mut rt, github.clone());
    github.connected = false;
    upsert(&mut rt, github.clone());
    github.authorization_url = Some(NEW_PAGE.into());
    upsert(&mut rt, github);
    assert_eq!(rt.take_url_requests().len(), 1);
}

#[test]
fn disconnecting_asks_first_and_says_what_happens() {
    let mut rt = at(SettingsSection::Connectors);
    let details = vec![Credential::Token];
    let cases = [
        (
            (true, details.clone()),
            "It leaves the list and its saved details are deleted.",
        ),
        (
            (false, details),
            "Its saved session is deleted. It stays in the list, with the details you entered.",
        ),
        (
            (false, Vec::new()),
            "Its saved session is deleted. It stays in the list.",
        ),
    ];
    for ((added, credentials), outcome) in cases {
        receive(&mut rt, |state| {
            let github = &mut state.connectors.servers[1];
            github.added = added;
            github.credentials = credentials;
        });
        choose(&mut rt, "github", "server-disconnect");
        assert!(shows(&rt, "Disconnect GitHub?") && shows(&rt, outcome));
        let focused = rt.elements().into_iter().find(|e| e.focused).unwrap();
        assert_eq!(focused.key.as_deref(), Some("disconnect-cancel"));
        press(&mut rt, Key::Escape);
        assert!(rt.state.settings.acting.is_none() && sent(&rt).is_empty());
        assert_eq!(rt.state.nav.settings, Some(SettingsSection::Connectors));
    }
    choose(&mut rt, "github", "server-disconnect");
    click(&mut rt, "disconnect-confirm");
    let server = "github".into();
    let disconnect = connectors::Command::Disconnect { server };
    assert_eq!(sent(&rt), [Command::Connectors(disconnect)]);
}

#[test]
fn only_the_keyboard_shows_a_focus_ring_on_cancel() {
    for by_keys in [true, false] {
        let mut rt = at(SettingsSection::Connectors);
        press_on(&mut rt, "server-menu-github", by_keys);
        press_on(&mut rt, "server-disconnect", by_keys);
        assert!(focused(&rt).ends_with("disconnect-cancel"));
        rt.update(move |_, tx| assert_eq!(tx.focus_visible(), by_keys));
    }
}

#[test]
fn separators_alone_do_not_delete_the_saved_scopes() {
    let mut rt = at(SettingsSection::Connectors);
    receive(&mut rt, |state| {
        state.connectors.servers[1].credentials = vec![Credential::Scopes];
    });
    choose(&mut rt, "github", "server-change");
    press(&mut rt, Key::Text(" , ".into()));
    press(&mut rt, Key::Enter);
    assert!(sent(&rt).is_empty());
}

#[test]
fn a_question_goes_away_with_its_row() {
    let mut rt = at(SettingsSection::Connectors);
    receive(&mut rt, |state| state.connectors.servers[2].added = true);
    click(&mut rt, "connect-linear");
    choose(&mut rt, "linear", "server-disconnect");
    answer(&mut rt, |linear| linear.missing = client());
    click(&mut rt, "credentials-cancel");
    assert!(rt.find("disconnect-confirm").is_none());

    choose(&mut rt, "linear", "server-disconnect");
    receive(&mut rt, |state| {
        state.connectors.servers.remove(2);
    });
    rt.update(|s, tx| {
        poll(s, &[], tx.clock(), tx);
    });
    assert!(rt.state.settings.acting.is_none());
}

#[test]
fn a_row_has_a_menu_only_when_there_is_something_to_do() {
    let mut rt = at(SettingsSection::Connectors);
    assert!(rt.find("server-menu-gcal").is_some());
    assert!(rt.find("server-menu-linear").is_none());
    receive(&mut rt, |state| state.connectors.servers[2].added = true);
    click(&mut rt, "server-menu-linear");
    assert!(rt.find("server-disconnect").is_some());
    assert!(rt.find("server-change").is_none());
}

#[test]
fn a_connected_server_is_no_longer_awaited() {
    let mut rt = at(SettingsSection::Connectors);
    click(&mut rt, "connect-linear");
    receive(&mut rt, |_| {});
    receive(&mut rt, |state| {
        let linear = &mut state.connectors.servers[2];
        linear.connected = false;
        linear.authorization_url = Some("https://linear.example/authorize".into());
    });
    assert!(rt.take_url_requests().is_empty());
    assert!(rt.find_by_role("button", "Authorize Linear").is_ok());
}

#[test]
fn adding_a_server_leaves_the_catalog_cards_alone() {
    let mut rt = at(SettingsSection::Connectors);
    click(&mut rt, "connector-add");
    click(&mut rt, "server-target");
    press(&mut rt, Key::Text("uvx postgres-mcp".into()));
    click(&mut rt, "server-submit");
    assert!(rt.find_by_role("button", "Connect Postgres").is_ok());
}

#[test]
fn learning_offers_only_providers_with_models() {
    let mut rt = at(SettingsSection::General);
    receive(&mut rt, |state| {
        state.providers.providers.clear();
        state.settings.providers[2].default_model.clear();
    });
    click(&mut rt, "learning-provider");
    assert!(rt.find("learning-provider-google").is_some());
    assert!(rt.find("learning-provider-openai").is_none());
}

#[test]
fn a_list_without_options_keeps_tab_inside() {
    for by_keys in [true, false] {
        let mut rt = at(SettingsSection::General);
        receive(&mut rt, |state| {
            state.providers.providers.clear();
            for provider in &mut state.settings.providers {
                provider.default_model.clear();
            }
        });
        press_on(&mut rt, "learning-model", by_keys);
        press(&mut rt, Key::Tab);
        assert!(
            focused(&rt).ends_with("learning-model-menu"),
            "{}",
            focused(&rt)
        );
    }
}

#[test]
fn nothing_can_be_edited_before_the_first_snapshot() {
    let mut state = AppState::with(WorkspaceState::default());
    open(&mut state, SettingsSection::General);
    let mut rt = Runtime::new(state, app::view, (1440.0, 900.0), Env::new(true, 1.0));
    rt.frame(0.0);
    assert!(rt.find("compact-80").is_none());
    assert!(shows(&rt, "No connection to the daemon."));
}

fn awaits_a_vendor(rt: &mut Runtime<AppState>) -> u16 {
    let port = expect_on_a_free_port(&mut rt.state.settings.logins, "s1", LIFETIME);
    receive(rt, |state| {
        state.connectors.servers[2].authorization_url = Some(authorization(port, "s1"));
    });
    port
}

#[test]
fn the_vendor_return_reaches_the_daemon() {
    let mut rt = at(SettingsSection::Connectors);
    let woken = woken_by(&mut rt.state.settings.logins);
    let port = awaits_a_vendor(&mut rt);
    let target = "/oauth/callback?code=c1&state=s1";
    visit(Ipv4Addr::LOCALHOST.into(), port, target);
    woken.recv_timeout(Duration::from_secs(10)).unwrap();
    rt.update(|s, tx| {
        poll(s, &[], tx.clock(), tx);
    });
    let callback_url = format!("http://localhost:{port}{target}");
    let command = connectors::Command::CompleteAuthorization { callback_url };
    assert_eq!(sent(&rt), [Command::Connectors(command)]);
}

#[test]
fn a_login_the_daemon_closed_is_no_longer_caught() {
    let mut rt = at(SettingsSection::Connectors);
    let port = awaits_a_vendor(&mut rt);
    receive(&mut rt, |state| {
        state.connectors.servers[2].authorization_url = None;
    });
    assert!(closes(port));
}

#[test]
fn a_busy_port_stops_the_login_only_when_the_daemon_is_elsewhere() {
    let taken = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port = taken.local_addr().unwrap().port();
    let url = authorization(port, "s1");
    let mut rt = at(SettingsSection::Connectors);
    rt.update(|s, tx| log_in(s, &url, true, tx));
    rt.frame(STEP.into());
    let busy = format!("Port {port} is in use on this computer");
    assert!(shows(&rt, &busy));
    assert!(rt.take_url_requests().is_empty());

    let mut rt = at(SettingsSection::Connectors);
    rt.update(|s, tx| log_in(s, &url, false, tx));
    rt.frame(STEP.into());
    assert!(!shows(&rt, &busy));
    assert_eq!(rt.take_url_requests(), [url]);
}

#[test]
fn amounts_agree_with_their_noun_in_both_languages() {
    let both = |text: fn(Lang, usize) -> String, count| Lang::ALL.map(|lang| text(lang, count));
    assert_eq!(both(texts::folders, 1), ["1 folder", "1 carpeta"]);
    assert_eq!(both(texts::folders, 2), ["2 folders", "2 carpetas"]);
    assert_eq!(both(texts::servers, 1), ["1 server", "1 servidor"]);
    assert_eq!(both(texts::servers, 2), ["2 servers", "2 servidores"]);
    assert_eq!(both(texts::tools, 1), ["1 tool", "1 herramienta"]);
    assert_eq!(both(texts::tools, 2), ["2 tools", "2 herramientas"]);

    let policy = |allowed, disabled| texts::policy(Lang::Es, allowed, disabled);
    assert_eq!(policy(1, 2), "1 permitida · 2 desactivadas");
    assert_eq!(policy(2, 1), "2 permitidas · 1 desactivada");
}
#[test]
fn settings_navigation_omits_saved_agents_section() {
    let rt = at(SettingsSection::General);
    let has_key = |key: &str| rt.elements().iter().any(|e| e.key.as_deref() == Some(key));
    assert!(has_key("settings-nav-general"));
    assert!(!has_key("settings-nav-chief"));
    assert!(has_key("settings-nav-projects"));
    assert!(!has_key("settings-nav-agents"));
}

#[test]
fn connectors_has_no_global_watchers_tab_or_editor() {
    for lang in Lang::ALL {
        let mut state = AppState::demo_in(lang);
        open(&mut state, SettingsSection::Connectors);
        let mut rt = Runtime::new(state, app::view, (1440.0, 900.0), Env::new(true, 1.0));
        rt.frame(0.0);

        assert!(
            rt.find("connectors-domain-tabs").is_none(),
            "global Connectors domain tabs should not render ({lang:?})"
        );
        assert!(
            rt.find("connectors-tab-watchers").is_none(),
            "global Watchers tab should not render ({lang:?})"
        );
        assert!(
            rt.find("watcher-add").is_none(),
            "global Watchers add button should not render ({lang:?})"
        );
        assert!(
            rt.find("watcher-row-sentry-prod").is_none(),
            "global watcher rows should not render in Settings > Connectors ({lang:?})"
        );
        assert!(
            !shows(&rt, "Watchers"),
            "Watchers label should not appear in Settings > Connectors ({lang:?})"
        );
        assert!(
            rt.find("connector-search").is_some(),
            "Servers search should render directly in Settings > Connectors ({lang:?})"
        );
        assert!(
            rt.find("connector-add").is_some(),
            "Add server button should render in Settings > Connectors ({lang:?})"
        );
        assert!(
            !rt.state.client.state().connectors.watchers.is_empty(),
            "Underlying watchers state stays intact in workspace state ({lang:?})"
        );
    }
}

#[test]
fn mobile_code_shows_endpoint_host_without_changing_tab_order() {
    assert_eq!(
        mobile::endpoint_host(
            "mangoharness://connect?url=http%3A%2F%2F100.64.0.7%3A4870&code=4f1d2c3b"
        )
        .as_deref(),
        Some("100.64.0.7:4870")
    );
    assert_eq!(
        mobile::endpoint_host(
            "mangoharness://connect?url=https%3A%2F%2Fmy-mac.tail1234.ts.net%2F&code=4f1d2c3b"
        )
        .as_deref(),
        Some("my-mac.tail1234.ts.net")
    );
    assert_eq!(
        mobile::endpoint_host("mangoharness://connect?url=HTTPS%3A%2F%2Fmac.ts.net%2F").as_deref(),
        Some("mac.ts.net")
    );
    assert_eq!(mobile::endpoint_host("mangoharness://connect"), None);
    assert_eq!(
        mobile::endpoint_host("mangoharness://connect?url=javascript%3Aalert(1)"),
        None
    );
    assert_eq!(mobile::endpoint_host("mangoharness://connect?url="), None);

    let mut rt = at(SettingsSection::General);
    press_on(&mut rt, "mobile-code", true);
    assert!(rt.find("mobile-qr").is_some());
    assert!(shows(&rt, "100.64.0.7:4870"));
    let endpoint = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("mobile-endpoint"))
        .expect("mobile-endpoint caption");
    assert!(!endpoint.focusable);
    assert!(rt.find("mobile-copy").is_some());

    for _ in 0..2 {
        assert!(focused(&rt).contains("mobile-popover"), "{}", focused(&rt));
        press(&mut rt, Key::Tab);
    }
    assert!(focused(&rt).ends_with("mobile-copy"), "{}", focused(&rt));
}

#[test]
fn phone_code_and_error_scenes_render_in_both_languages() {
    let find_scene = |name: &str| {
        crate::scenes::SCENES
            .iter()
            .find(|(scene, _)| *scene == name)
            .map(|(_, apply)| *apply)
            .unwrap_or_else(|| panic!("missing scene {name}"))
    };
    for lang in Lang::ALL {
        for scene in ["settings-phone-code", "settings-phone-code-light"] {
            let mut code_state = AppState::demo_in(lang);
            find_scene(scene)(&mut code_state);
            let mut code_rt =
                Runtime::new(code_state, app::view, (1440.0, 900.0), Env::new(true, 1.0));
            code_rt.frame(0.0);
            assert!(code_rt.find("mobile-popover").is_some(), "{scene} {lang:?}");
            assert!(code_rt.find("mobile-qr").is_some(), "{scene} {lang:?}");
            assert!(shows(&code_rt, "100.64.0.7:4870"), "{scene} {lang:?}");
            assert!(code_rt.find("mobile-copy").is_some(), "{scene} {lang:?}");
            assert!(code_rt.find("mobile-retry").is_none(), "{scene} {lang:?}");
        }

        for scene in ["settings-phone-error", "settings-phone-error-light"] {
            let mut err_state = AppState::demo_in(lang);
            find_scene(scene)(&mut err_state);
            let mut err_rt =
                Runtime::new(err_state, app::view, (1440.0, 900.0), Env::new(true, 1.0));
            err_rt.frame(0.0);
            assert!(err_rt.find("mobile-popover").is_some(), "{scene} {lang:?}");
            assert!(err_rt.find("mobile-qr").is_none(), "{scene} {lang:?}");
            assert!(err_rt.find("mobile-copy").is_none(), "{scene} {lang:?}");
            assert!(err_rt.find("mobile-retry").is_some(), "{scene} {lang:?}");
            assert!(shows(&err_rt, texts::NO_CODE.get(lang)), "{scene} {lang:?}");
            assert!(
                shows(&err_rt, texts::NO_TAILSCALE_DEMO.get(lang)),
                "{scene} {lang:?}"
            );
        }
    }
}

#[test]
fn default_provider_reconciles_effort_on_model_and_provider_switch() {
    let mut rt = at(SettingsSection::General);
    click(&mut rt, "default-provider");
    click(&mut rt, "default-model-claude-sonnet-4.6");
    click(&mut rt, "default-effort-max");
    assert_eq!(settings(&rt).chief.effort, "max");
    assert_eq!(settings(&rt).providers[0].default_effort, "max");

    // claude-haiku-4.5 does not support "max" -> clears both chief.effort and provider default_effort.
    click(&mut rt, "default-model-claude-haiku-4.5");
    assert_eq!(settings(&rt).chief.effort, "");
    assert_eq!(settings(&rt).providers[0].default_effort, "");
    assert!(rt.find("default-effort-max").is_none());

    // Selecting "high" and switching to Google (gemini-3-flash supports "high") preserves it.
    click(&mut rt, "default-effort-high");
    assert_eq!(settings(&rt).chief.effort, "high");
    click(&mut rt, "default-provider-google");
    assert_eq!(settings(&rt).chief.provider, "google");
    assert_eq!(settings(&rt).chief.effort, "high");

    // Switching to OpenCode big-pickle hides the effort slider and clears effort.
    click(&mut rt, "default-provider-opencode");
    click(&mut rt, "default-model-opencode-big-pickle");
    assert_eq!(settings(&rt).chief.effort, "");
    let opencode_cfg = settings(&rt)
        .providers
        .iter()
        .find(|p| p.id == "opencode")
        .unwrap();
    assert_eq!(opencode_cfg.default_effort, "");
    assert!(rt.find("default-effort-track").is_none());
}
