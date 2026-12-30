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
            expression: None,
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

    fn fill_y_bounds(shape: &rune::Shape) -> Vec<(f32, f32)> {
        shape
            .ops
            .iter()
            .filter_map(|op| match op {
                rune::shape::Op::Fill { points, .. } => {
                    let min_y = points.iter().map(|p| p[1]).fold(f32::INFINITY, f32::min);
                    let max_y = points
                        .iter()
                        .map(|p| p[1])
                        .fold(f32::NEG_INFINITY, f32::max);
                    Some((min_y, max_y))
                }
                rune::shape::Op::FillCompound { contours, .. } => contours.first().map(|pts| {
                    let min_y = pts.iter().map(|p| p[1]).fold(f32::INFINITY, f32::min);
                    let max_y = pts.iter().map(|p| p[1]).fold(f32::NEG_INFINITY, f32::max);
                    (min_y, max_y)
                }),
                rune::shape::Op::FillArea { area, .. } => area.bounds().map(|b| (b[1], b[3])),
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
    let body_fills = fill_y_bounds(&body_only).len();
    assert_eq!(body_fills, 2);

    let eye_height = |shape: &rune::Shape| -> f32 {
        let fills = fill_y_bounds(shape);
        assert!(fills.len() >= body_fills + 2, "expected two eye fills");
        let (min_y, max_y) = fills[body_fills];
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

#[test]
fn deployed_avatar_prefers_task_fold_avatar_expression_over_unrelated_name_collision() {
    let mut settings = mh_protocol::settings::State::default();
    settings.agents.push(mh_protocol::settings::AgentProfile {
        id: "lyddia".into(),
        name: "Audit RLS".into(),
        avatar: mh_protocol::settings::Avatar {
            expression: "happy".into(),
            shape: "heart".into(),
            color: "#f094d0".into(),
        },
        provider: "openai".into(),
        model: String::new(),
        effort: String::new(),
        instructions: String::new(),
        default_project: Some("lyddia".into()),
    });
    let agent = mh_protocol::agents::Agent {
        id: "audit-rls-1".into(),
        name: "Audit RLS".into(),
        folder: "shield".into(),
        provider: "anthropic".into(),
        model: None,
        effort: None,
        task: "Audit RLS policies".into(),
        status: mh_protocol::agents::Status::Running,
        started_at: 1,
        finished_at: None,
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
        profile_id: None,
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
    };
    let resolved = super::deployed_avatar(&agent, &settings).expect("task fold avatar");
    assert_eq!(resolved.shape, "shield");
    assert_eq!(resolved.color, "#a3e0df");
    assert_eq!(resolved.expression, "focused");

    // Explicit --avatar override combined with --agent keeps the overridden Fold avatar.
    let mut with_profile_override = agent.clone();
    with_profile_override.profile_id = Some("lyddia".into());
    with_profile_override.avatar = AgentAvatar {
        shape: "star".into(),
        color: "#f29191".into(),
        expression: Some("excited".into()),
    };
    let overridden =
        super::deployed_avatar(&with_profile_override, &settings).expect("overridden avatar");
    assert_eq!(overridden.shape, "star");
    assert_eq!(overridden.color, "#f29191");
    assert_eq!(overridden.expression, "excited");

    // Pre-PR persisted profile agents (no expression on AgentAvatar) still resolve from profile.
    let mut legacy_profile_agent = agent;
    legacy_profile_agent.profile_id = Some("lyddia".into());
    legacy_profile_agent.avatar = AgentAvatar {
        shape: "bean".into(),
        color: "durazno".into(),
        expression: None,
    };
    let legacy = super::deployed_avatar(&legacy_profile_agent, &settings).expect("legacy profile");
    assert_eq!(legacy.shape, "heart");
    assert_eq!(legacy.color, "#f094d0");
    assert_eq!(legacy.expression, "happy");
}
