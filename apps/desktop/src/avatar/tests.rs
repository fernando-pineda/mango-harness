use mh_protocol::agents::AgentAvatar;
use rune::Color;
use rune::text::TextSystem;

use super::{
    AGENTS, AvatarPose, BotAvatarMode, DEFAULT_HEX, Eyes, FoldShape, SWATCHES, agent_of,
    bot_avatar_eyes, bot_avatar_mode, hex_to_hsb, hsb_to_hex, is_preset_hex, resolve_hex,
};

#[test]
fn board_ui_shapes_expressions_and_swatches_are_complete() {
    assert_eq!(FoldShape::ALL.len(), 9);
    assert_eq!(Eyes::ALL.len(), 16);
    assert_eq!(SWATCHES.len(), 9);
    assert_eq!(FoldShape::from_id("bean"), FoldShape::Slender);
    assert_eq!(FoldShape::from_id("squircle"), FoldShape::Pocket);
    assert_eq!(FoldShape::from_id("diamante"), FoldShape::Diamond);
    assert_eq!(FoldShape::from_id("escudo"), FoldShape::Shield);
    assert_eq!(Eyes::from_id("feliz"), Eyes::Happy);
    assert_eq!(Eyes::from_id("guino"), Eyes::Wink);
    assert_eq!(Eyes::from_id("unknown"), Eyes::Neutral);
}

#[test]
fn hex_and_legacy_color_resolution_work() {
    assert_eq!(resolve_hex(""), DEFAULT_HEX);
    assert_eq!(resolve_hex("durazno"), DEFAULT_HEX);
    assert!(is_preset_hex("durazno"));
    assert_eq!(resolve_hex("#3a7bd5"), "#3a7bd5");
    assert!(!is_preset_hex("#3a7bd5"));
    let (h, s, v) = hex_to_hsb("#3a7bd5");
    assert_eq!(hsb_to_hex(h, s, v), "#3a7bd5");
}

#[test]
fn painted_agent_art_keeps_its_own_colors() {
    let mut text = TextSystem::default();
    for agent in &AGENTS {
        let pixels = text
            .color_icon(&agent.art, 96, Color::BLACK, false)
            .unwrap_or_else(|| panic!("{} has no colors", agent.art.name));
        let painted = pixels
            .rgba()
            .as_chunks::<4>()
            .0
            .iter()
            .any(|p| p[3] == 255 && p[0].max(p[1]).max(p[2]) > 128);
        assert!(painted, "{} draws nothing", agent.art.name);
    }
}

#[test]
fn agents_resolve_by_prototype_key() {
    let ids: Vec<_> = AGENTS.iter().map(|a| a.id).collect();
    assert_eq!(ids, mh_protocol::agents::AGENT_SHAPES);
    for id in ids {
        let avatar = AgentAvatar {
            shape: id.into(),
            color: String::new(),
        };
        assert_eq!(agent_of(&avatar).id, id);
    }
}

#[test]
fn orbit_chip_brows_stay_scaled_and_separated() {
    for eyes in Eyes::ALL {
        let shape = super::fold::draw_chip_face(eyes, DEFAULT_HEX);
        let fills: Vec<&Vec<[f32; 2]>> = shape
            .ops
            .iter()
            .filter_map(|op| match op {
                rune::shape::Op::Fill { points, .. } => Some(points),
                _ => None,
            })
            .collect();
        if fills.len() == 4 {
            let left_brow = fills[1];
            let right_brow = fills[3];
            let left_max_x = left_brow
                .iter()
                .map(|p| p[0])
                .fold(f32::NEG_INFINITY, f32::max);
            let right_min_x = right_brow
                .iter()
                .map(|p| p[0])
                .fold(f32::INFINITY, f32::min);
            assert!(
                left_max_x < right_min_x,
                "{eyes:?} chip brows overlapped: left_max_x={left_max_x}, right_min_x={right_min_x}"
            );
            for pt in left_brow.iter().chain(right_brow.iter()) {
                assert!(
                    (0.0..=34.0).contains(&pt[0]) && (0.0..=34.0).contains(&pt[1]),
                    "{eyes:?} chip brow escaped 34x34 viewbox: {pt:?}"
                );
            }
        }
    }
}

#[test]
fn bot_avatar_mode_and_expression_select_working_vs_sleeping() {
    assert_eq!(bot_avatar_mode(true), BotAvatarMode::Working);
    assert_eq!(bot_avatar_mode(false), BotAvatarMode::Sleeping);

    assert_eq!(
        bot_avatar_eyes("happy", BotAvatarMode::Working),
        Eyes::Happy
    );
    assert_eq!(
        bot_avatar_eyes("focused", BotAvatarMode::Working),
        Eyes::Focused
    );
    assert_eq!(
        bot_avatar_eyes("sleepy", BotAvatarMode::Working),
        Eyes::Neutral
    );

    for eyes in Eyes::ALL {
        assert_eq!(
            bot_avatar_eyes(eyes.id(), BotAvatarMode::Sleeping),
            Eyes::Sleepy
        );
    }
}

#[test]
fn sleeping_pose_renders_closed_resting_eyes_without_animation() {
    let default_pose = AvatarPose::default();
    assert!(!default_pose.animated);
    assert!(!default_pose.sleeping);
    assert!((default_pose.blink - 1.0).abs() < 1e-6);

    let sleep_pose = AvatarPose::sleeping();
    assert!(!sleep_pose.animated);
    assert!(sleep_pose.sleeping);
    assert!(sleep_pose.blink < 0.5);

    let working_pose = AvatarPose::at(1.25);
    assert!(working_pose.animated);
    assert!(!working_pose.sleeping);

    fn fill_contours(shape: &rune::Shape) -> Vec<&Vec<[f32; 2]>> {
        shape
            .ops
            .iter()
            .filter_map(|op| match op {
                rune::shape::Op::Fill { points, .. } => Some(points),
                rune::shape::Op::FillCompound { contours, .. } => contours.first(),
                _ => None,
            })
            .collect()
    }

    let body_only = super::fold::draw_fold_shape(
        FoldShape::Slender,
        Eyes::Neutral,
        DEFAULT_HEX,
        54.0,
        default_pose,
        false,
    );
    let body_fills = fill_contours(&body_only).len();
    assert_eq!(body_fills, 2);

    let eye_height = |shape: &rune::Shape| -> f32 {
        let fills = fill_contours(shape);
        assert!(fills.len() >= body_fills + 2, "expected two eye fills");
        let left_eye = fills[body_fills];
        let min_y = left_eye.iter().map(|p| p[1]).fold(f32::INFINITY, f32::min);
        let max_y = left_eye
            .iter()
            .map(|p| p[1])
            .fold(f32::NEG_INFINITY, f32::max);
        max_y - min_y
    };

    let awake = super::fold::draw_fold_shape(
        FoldShape::Slender,
        Eyes::Neutral,
        DEFAULT_HEX,
        54.0,
        default_pose,
        true,
    );
    let sleeping = super::fold::draw_fold_shape(
        FoldShape::Slender,
        Eyes::Sleepy,
        DEFAULT_HEX,
        54.0,
        sleep_pose,
        true,
    );
    assert!(
        eye_height(&sleeping) < eye_height(&awake) * 0.5,
        "sleeping lids ({}) should be clearly more closed than awake eyes ({})",
        eye_height(&sleeping),
        eye_height(&awake)
    );
}
