use mh_client::{Failure, Problem};
use mh_protocol::journeys::{Command as JourneyCommand, Event as JourneyEvent};
use mh_protocol::{Command, Event};
use rune::{Color, Key};

use super::{ToolMode, list, scenes, viewer};
use crate::app::{self, JourneysView};
use crate::panel::testing::Harness;

const COMMENT: &str = "kn-c1";

#[test]
fn the_list_filters_and_opens_a_journey() {
    let mut ui = Harness::new(scenes::journeys_list);
    ui.click("journeys-search");
    ui.type_text("shield");
    assert!(ui.shows(&list::card_key("shield-rls")));
    assert!(!ui.shows(&list::card_key("kinal-onboarding")));
    ui.click(&list::card_key("shield-rls"));
    assert_eq!(
        ui.state().nav.journeys,
        Some(JourneysView::Viewer("shield-rls".into()))
    );
    assert_eq!(ui.focused().as_deref(), Some(viewer::BACK_KEY));
}

#[test]
fn journeys_shield_the_workspace_behind_them() {
    let mut ui = Harness::new(scenes::journeys_list);
    ui.click_at(1200.0, 850.0);
    assert_eq!(ui.state().nav.drawer, None);
    assert_eq!(ui.state().nav.journeys, Some(JourneysView::List));
}

#[test]
fn a_search_without_matches_says_so() {
    let mut ui = Harness::new(scenes::journeys_list);
    ui.click("journeys-search");
    ui.type_text("nada");
    assert!(ui.labels().contains("No journeys match"));
}

#[test]
fn escape_unwinds_reply_viewer_and_list() {
    let mut ui = Harness::new(scenes::journey_viewer);
    ui.click(&viewer::reply_button_key(COMMENT));
    assert_eq!(ui.focused().as_deref(), Some(viewer::REPLY_KEY));
    ui.escape();
    assert_eq!(ui.state().journeys.replying, None);
    assert!(ui.shows("journey-viewer"));
    ui.escape();
    assert_eq!(ui.state().nav.journeys, Some(JourneysView::List));
    ui.escape();
    assert_eq!(ui.state().nav.journeys, None);
    assert!(!ui.shows("journeys"));
}

#[test]
fn a_screen_preview_fits_cleanly_steps_and_escape_goes_back() {
    let mut ui = Harness::new(scenes::journey_viewer);
    let screen = super::shown(ui.state()).unwrap().screens[0].id.clone();
    let opener = viewer::enlarge_key(&screen);
    ui.click(&opener);
    let elements = ui.0.elements();
    let image = elements
        .iter()
        .find(|e| e.key.as_deref() == Some("enlarged-image"))
        .expect("preview image visible");
    assert_eq!(image.rect[2..], [612.0, 384.0]);
    ui.click("journey-preview-next");
    assert_eq!(ui.state().journeys.preview.as_deref(), Some("cuenta"));
    ui.escape();
    assert!(!ui.shows("enlarged") && ui.shows("journey-viewer"));
    assert_eq!(ui.focused(), Some(viewer::enlarge_key("cuenta")));
}

#[test]
fn a_tall_mobile_preview_fits_inside_the_viewport_without_clipping() {
    let mut ui = Harness::new(|s| {
        s.edit_offline(|state| {
            let mobile = state
                .journeys
                .journeys
                .iter_mut()
                .find(|j| j.id == "medstone-checkout")
                .unwrap();
            mobile.screens[0].dark_size = Some([1170, 2532]);
        });
        s.nav.journeys = Some(JourneysView::Viewer("medstone-checkout".into()));
    });
    ui.click(&viewer::enlarge_key("carrito"));
    let elements = ui.0.elements();
    let image = elements
        .iter()
        .find(|e| e.key.as_deref() == Some("enlarged-image"))
        .expect("mobile preview image visible");
    assert!(
        image.rect[3] <= 760.0,
        "height overflowed: {:?}",
        image.rect
    );
    assert!(
        image.rect[2] <= 1350.0,
        "width overflowed: {:?}",
        image.rect
    );
}

#[test]
fn an_empty_list_stays_quiet_until_the_workspace_arrives() {
    let mut ui = Harness::new(|s| {
        s.edit_offline(|state| state.journeys.journeys.clear());
        s.ready = false;
        scenes::journeys_list(s);
    });
    assert!(!ui.labels().contains("No journeys yet"));
    assert!(ui.shows("journeys-loading"));
    ui.update(|s| s.startup_notice = Some("Connecting".into()));
    assert!(!ui.shows("journeys-loading"));
    ui.update(|s| s.ready = true);
    assert!(ui.labels().contains("No journeys yet"));
}

#[test]
fn a_reply_draft_survives_closing_its_composer() {
    let mut ui = Harness::new(scenes::journey_viewer);
    ui.click(&viewer::reply_button_key(COMMENT));
    assert!(!ui.shows(&viewer::reply_button_key(COMMENT)));
    ui.type_text("De acuerdo");
    ui.escape();
    ui.click(&viewer::reply_button_key(COMMENT));
    assert_eq!(ui.state().journeys.drafts[COMMENT].text, "De acuerdo");
}

#[test]
fn a_rejected_reply_gives_its_text_back() {
    let mut ui = Harness::new(scenes::journey_viewer);
    ui.click(&viewer::reply_button_key(COMMENT));
    ui.type_text("De acuerdo");
    ui.click("journey-reply-send");
    assert!(ui.state().journeys.drafts.is_empty());
    let failure = Failure {
        command: ui.sent()[0].clone(),
        problem: Problem::Refused("sin conexión".into()),
    };
    ui.0.update(|s, tx| app::report_failure(s, failure, tx));
    ui.0.frame(1.0);
    ui.click(&viewer::reply_button_key(COMMENT));
    assert_eq!(ui.state().journeys.drafts[COMMENT].text, "De acuerdo");
}

#[test]
fn escape_closes_the_list_left_by_a_removed_journey() {
    let mut ui = Harness::new(scenes::journey_viewer);
    ui.receive(&Event::Journeys(JourneyEvent::JourneyRemoved {
        id: "kinal-onboarding".into(),
    }));
    assert!(ui.shows("journeys-list"));
    ui.escape();
    assert_eq!(ui.state().nav.journeys, None);
}

#[test]
fn a_nameless_author_is_the_owner() {
    let mut ui = Harness::new(|s| {
        s.edit_offline(|state| state.journeys.journeys[1].comments[0].author.clear());
        scenes::journey_viewer(s);
    });
    assert!(ui.labels().contains("Comment by Owner"));
    ui.click(&viewer::reply_button_key(COMMENT));
    assert!(ui.labels().contains("Reply to Owner"));
}

#[test]
fn a_reply_reaches_its_comment() {
    let mut ui = Harness::new(scenes::journey_viewer);
    ui.click(&viewer::reply_button_key(COMMENT));
    ui.click("journey-reply-send");
    assert!(ui.sent().is_empty());
    ui.type_text("De acuerdo");
    ui.click("journey-reply-send");
    assert_eq!(
        ui.sent(),
        [Command::Journeys(JourneyCommand::Reply {
            journey: "kinal-onboarding".into(),
            comment: COMMENT.into(),
            body: "De acuerdo".into(),
        })]
    );
    assert!(!ui.shows(viewer::REPLY_KEY));
}

#[test]
fn a_comment_is_resolved_loses_its_pin_and_can_be_reopened() {
    let mut ui = Harness::new(scenes::journey_viewer);
    let pin = format!("journey-pin-{COMMENT}");
    let settle = format!("journey-settle-{COMMENT}");
    let (journey, comment) = (String::from("kinal-onboarding"), String::from(COMMENT));
    assert!(ui.shows(&pin));
    ui.click(&settle);
    let resolve = JourneyCommand::Resolve {
        journey: journey.clone(),
        comment: comment.clone(),
    };
    assert_eq!(ui.sent(), [Command::Journeys(resolve)]);
    let mut resolved = ui.state().client.state().journeys.journeys[1].clone();
    resolved.comments[0].resolved = true;
    ui.receive(&Event::Journeys(JourneyEvent::JourneyUpserted(resolved)));
    assert!(!ui.shows(&pin));
    assert!(ui.labels().contains("None open"));
    ui.click(&settle);
    let reopen = JourneyCommand::Reopen { journey, comment };
    assert_eq!(ui.sent(), [Command::Journeys(reopen)]);
}

#[test]
fn a_pin_focuses_its_comment() {
    let mut ui = Harness::new(scenes::journey_viewer);
    ui.click(&format!("journey-pin-{COMMENT}"));
    assert_eq!(ui.state().journeys.focused.as_deref(), Some(COMMENT));
}

#[test]
fn dragging_the_canvas_pans_freely_and_go_start_returns_to_first_screen() {
    let mut ui = Harness::new(scenes::journey_viewer);
    let before = ui.state().journeys.camera.get();
    ui.drag_left(600.0, 300.0, 220.0);
    let after = ui.state().journeys.camera.get();
    assert!(
        (after.x - before.x) < -150.0,
        "camera did not pan freely: before={before:?} after={after:?}"
    );
    ui.click("journey-go-start");
    let at_start = ui.state().journeys.camera.get();
    assert!(
        (at_start.x - after.x).abs() > 20.0 || (at_start.scale - after.scale).abs() > 0.05,
        "go-to-start did not move camera: after={after:?} at_start={at_start:?}"
    );
}

#[test]
fn clicking_a_screen_in_comment_mode_saves_a_pin_and_send_button_batches_it() {
    let mut ui = Harness::new(scenes::journey_viewer);
    assert_eq!(ui.state().journeys.mode, ToolMode::Comment);
    ui.click("journey-screen-frame-bienvenida");
    assert!(ui.shows("journey-comment-composer"));
    ui.type_text("Alinear el botón");
    ui.click("journey-comment-save");
    assert!(!ui.shows("journey-comment-composer"));
    let sent = ui.sent();
    assert_eq!(sent.len(), 1);
    match &sent[0] {
        Command::Journeys(JourneyCommand::AddComment {
            journey,
            screen,
            bulk,
            body,
            ..
        }) => {
            assert_eq!(journey, "kinal-onboarding");
            assert_eq!(screen, "bienvenida");
            assert!(!bulk);
            assert_eq!(body, "Alinear el botón");
        }
        other => panic!("unexpected command: {other:?}"),
    }

    let mut updated = ui.state().client.state().journeys.journeys[1].clone();
    updated.comments.push(mh_protocol::journeys::Comment {
        id: "c-new".into(),
        screen: "bienvenida".into(),
        screens: Vec::new(),
        pin_x: 0.5,
        pin_y: 0.5,
        bulk: false,
        author: String::new(),
        body: "Alinear el botón".into(),
        at: mh_fixtures::NOW_MS,
        resolved: false,
        replies: Vec::new(),
        by_agent: false,
        delivered: false,
    });
    ui.receive(&Event::Journeys(JourneyEvent::JourneyUpserted(updated)));

    ui.click("journey-send-comments");
    assert_eq!(
        ui.sent().last(),
        Some(&Command::Journeys(JourneyCommand::SendComments {
            journey: "kinal-onboarding".into(),
        }))
    );
}

#[test]
fn select_mode_creates_a_bulk_comment_across_selected_frames() {
    let mut ui = Harness::new(scenes::journey_viewer);
    ui.click("journey-tool-select");
    assert_eq!(ui.state().journeys.mode, ToolMode::Select);
    ui.click("journey-screen-frame-bienvenida");
    ui.click("journey-screen-frame-cuenta");
    assert_eq!(ui.state().journeys.selected, vec!["bienvenida", "cuenta"]);
    assert!(ui.shows("journey-selection-bar"));
    ui.click("journey-bulk-start");
    assert!(ui.shows("journey-comment-composer"));
    ui.type_text("Unificar tipografía");
    ui.click("journey-comment-save");
    assert_eq!(
        ui.sent(),
        [Command::Journeys(JourneyCommand::AddComment {
            journey: "kinal-onboarding".into(),
            screen: "bienvenida".into(),
            screens: vec!["bienvenida".into(), "cuenta".into()],
            pin_x: 0.5,
            pin_y: 0.5,
            bulk: true,
            body: "Unificar tipografía".into(),
        })]
    );
}

#[test]
fn zoom_stays_in_range_and_resets_with_each_journey() {
    let mut ui = Harness::new(scenes::journey_viewer);
    for _ in 0..12 {
        ui.click("journey-zoom-in");
    }
    assert_eq!(ui.state().journeys.zoom(), 300);
    for _ in 0..24 {
        ui.click("journey-zoom-out");
    }
    assert_eq!(ui.state().journeys.zoom(), 15);
    ui.click("journey-zoom");
    assert_eq!(ui.state().journeys.zoom(), 100);
    ui.click(viewer::BACK_KEY);
    ui.click(&list::card_key("kinal-onboarding"));
    assert!(ui.state().journeys.zoom() <= 100);
}

#[test]
fn switching_theme_keeps_screen_frame_size_stable() {
    let mut ui = Harness::new(scenes::journey_viewer);
    let size_of = |ui: &Harness| {
        ui.0.elements()
            .iter()
            .find(|e| e.key.as_deref() == Some("journey-screen-frame-bienvenida"))
            .map(|e| [e.rect[2], e.rect[3]])
            .unwrap()
    };
    let dark_size = size_of(&ui);
    ui.click("journey-theme-light");
    let light_size = size_of(&ui);
    assert_eq!(dark_size, light_size);
}

#[test]
fn the_canvas_theme_is_independent_of_the_app() {
    let mut ui = Harness::new(scenes::journey_viewer);
    let board = |ui: &Harness| {
        let elements = ui.0.elements();
        let board = elements
            .iter()
            .find(|e| e.key.as_deref() == Some("journey-board"));
        board.unwrap().fill
    };
    assert_eq!(board(&ui), Color::srgb(0x151515));
    ui.click("journey-theme-light");
    assert_eq!(board(&ui), Color::srgb(0xf2f2f3));
    assert!(ui.state().dark());
}

#[test]
fn arrows_and_space_choose_the_canvas_theme() {
    let mut ui = Harness::new(scenes::journey_viewer);
    ui.0.update(|_, tx| tx.focus("journey-theme-dark", true));
    ui.0.frame(1.0);
    ui.press(Key::Right);
    assert_eq!(ui.focused().as_deref(), Some("journey-theme-light"));
    assert_eq!(ui.state().journeys.dark, None);
    ui.press(Key::Text(" ".into()));
    assert_eq!(ui.state().journeys.dark, Some(false));
}

#[test]
fn expanding_a_branch_shows_its_flow_screens() {
    let mut ui = Harness::new(|s| {
        s.nav.journeys = Some(JourneysView::Viewer("mango-harness".into()));
    });
    assert!(!ui.shows("journey-screen-settings-connectors"));
    ui.click("journey-branch-settings-flow");
    assert!(ui.shows("journey-screen-settings-connectors"));
    assert!(ui.shows("journey-region-settings-flow"));
}

#[test]
fn every_demo_journey_opens() {
    let ids = mh_fixtures::demo().journeys.journeys;
    for journey in ids {
        let ui = Harness::new(|s| {
            s.nav.journeys = Some(JourneysView::Viewer(journey.id.clone()));
        });
        assert!(ui.shows("journey-board"));
        assert!(ui.shows("journey-dock"));
        assert!(ui.shows("journey-minimap"));
        assert!(ui.shows("journey-go-start"));
    }
}
