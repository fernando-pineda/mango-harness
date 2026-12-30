use std::time::{Duration, Instant, UNIX_EPOCH};

use mh_i18n::Lang;
use mh_protocol::agents::{
    Agent, AgentAvatar, AgentMessage, AgentMessageSender, GroupMessage, GroupSender,
    SchedulePreset, ScheduledTask, Status, TaskSchedule, TaskTarget,
};
use mh_protocol::chat::{ActivityKind, ChiefActivity, ChiefSubagent, SubagentRunStatus};
use mh_protocol::connectors::WatcherStatus;
use mh_protocol::learning::bot_chat_task_id;
use rune::{Env, Key, KeyEvent, Mods, Runtime};

use crate::app::{AppState, Nav};
use crate::panel::bots::JoinedSelection;
use crate::panel::drawer;

const WINDOW: (f32, f32) = (1440.0, 900.0);

#[derive(Clone, Copy)]
struct HeavyOpts {
    bots: usize,
    deployed: usize,
    messages: usize,
    active_bots: usize,
    active_deployed: usize,
    chief_busy: bool,
    learning_active_other_bot: bool,
    floating_open: bool,
    frozen_now: bool,
}

impl Default for HeavyOpts {
    fn default() -> Self {
        Self {
            bots: 20,
            deployed: 250,
            messages: 500,
            active_bots: 0,
            active_deployed: 0,
            chief_busy: false,
            learning_active_other_bot: false,
            floating_open: false,
            frozen_now: false,
        }
    }
}

fn heavy_bots_v2_state(opts: HeavyOpts) -> AppState {
    let mut state = AppState::demo_in(Lang::En);
    state.nav = Nav::default(); // bots_v2 = true
    state.frozen_now = if opts.frozen_now {
        Some(mh_fixtures::NOW_MS)
    } else {
        None
    };
    state.panel.bots.joined = Some(JoinedSelection::Bot("bot-sol".into()));
    state.panel.bots.floating_agents_open = opts.floating_open;

    state.edit_offline(|w| {
        w.chat.chief_busy = opts.chief_busy;
        w.chat.chief_activity = opts.chief_busy.then_some(ChiefActivity {
            kind: ActivityKind::Thinking,
            target: None,
        });
        w.chat.chief_subagents.clear();
        if opts.chief_busy {
            w.chat.chief_subagents.push(ChiefSubagent {
                id: "chief-sub-1".into(),
                name: "Chief background worker".into(),
                task: "Background task".into(),
                status: SubagentRunStatus::Running,
                activity: None,
                started_at: mh_fixtures::NOW_MS - 10_000,
                finished_at: None,
            });
        }
        w.learning.active_tasks.clear();
        if opts.learning_active_other_bot {
            w.learning.active_tasks.push(bot_chat_task_id("bot-vera"));
        }
        for watcher in &mut w.connectors.watchers {
            watcher.status = WatcherStatus::Idle;
        }
        for a in &mut w.agents.agents {
            a.status = Status::Done;
            a.finished_at = Some(mh_fixtures::NOW_MS - 60_000);
            a.activity = None;
        }

        // Seed extra bots up to opts.bots.
        let template_bot: Agent = w
            .agents
            .agents
            .iter()
            .find(|a| a.id == "bot-kira")
            .cloned()
            .expect("bot-kira fixture");
        let existing_bots = w.agents.bots().count();
        for i in existing_bots..opts.bots {
            let mut b = template_bot.clone();
            b.id = format!("bot-extra-{i:02}");
            b.name = format!("Bot Extra {i:02}");
            b.status = Status::Done;
            b.finished_at = Some(mh_fixtures::NOW_MS - (i as i64) * 1_000);
            if let Some(cfg) = &mut b.bot {
                cfg.pinned = false;
                cfg.role = format!("Ops Specialist {i:02}");
            }
            b.messages = vec![AgentMessage {
                id: format!("bot-extra-{i:02}-m1"),
                sender: AgentMessageSender::Agent,
                text: format!(
                    "Checked **pipeline #{i}** with `cargo test` and [report](file:///tmp/r{i}.md) — all green."
                ),
                at: mh_fixtures::NOW_MS - (i as i64) * 5_000,
                attachments: Vec::new(),
                error: None,
                reply_to: None,
                scheduled_run: None,
                agent_completion: None,
            }];
            w.agents.agents.push(b);
        }

        // Mark opts.active_bots bots as Running.
        let mut active_marked = 0usize;
        for a in &mut w.agents.agents {
            if a.is_bot() && active_marked < opts.active_bots {
                a.status = Status::Running;
                a.finished_at = None;
                a.activity = Some(ChiefActivity {
                    kind: ActivityKind::Thinking,
                    target: Some("Analyzing metrics".into()),
                });
                active_marked += 1;
            }
        }

        // Seed opts.deployed non-bot agents parented to bot-sol.
        let template_dep: Agent = w
            .agents
            .agents
            .iter()
            .find(|a| a.id == "tito")
            .cloned()
            .expect("tito fixture");
        for i in 0..opts.deployed {
            let mut dep = template_dep.clone();
            dep.id = format!("dep-{i:03}");
            dep.name = format!("Worker {i:03}");
            dep.task = format!("Audit module {i:03} latency & memory allocations");
            dep.parent = Some("bot-sol".into());
            dep.archived = false;
            dep.inspector = None;
            dep.messages.clear();
            dep.started_at = mh_fixtures::NOW_MS - ((i as i64) + 10) * 1_000;
            if i < opts.active_deployed {
                dep.status = Status::Running;
                dep.finished_at = None;
                dep.activity = Some(ChiefActivity {
                    kind: ActivityKind::Running,
                    target: Some(format!("step {i}")),
                });
            } else {
                dep.status = Status::Done;
                dep.finished_at = Some(dep.started_at + 45_000);
                dep.activity = None;
            }
            w.agents.agents.push(dep);
        }

        // Seed opts.messages on bot-sol.
        if let Some(sol) = w.agents.agents.iter_mut().find(|a| a.id == "bot-sol") {
            sol.messages.clear();
            for i in 0..opts.messages {
                let is_owner = i % 2 == 0;
                let reply_to = (i > 4 && i % 7 == 0).then(|| format!("sol-msg-{:04}", i - 3));
                sol.messages.push(AgentMessage {
                    id: format!("sol-msg-{i:04}"),
                    sender: if is_owner {
                        AgentMessageSender::Chief
                    } else {
                        AgentMessageSender::Agent
                    },
                    text: if is_owner {
                        format!(
                            "Check cohort #{i} conversion and verify `billing.rs` with @bot-vera."
                        )
                    } else {
                        format!(
                            "### Update #{i}\n\nReviewed **cohort {i}** across `apps/desktop` and `crates/mh-runtime`:\n- Latency p95: `14.{:02}ms`\n- Active workers: `{}`\n\nAll checks are green.",
                            i % 99,
                            i % 12
                        )
                    },
                    at: mh_fixtures::NOW_MS - ((opts.messages - i) as i64) * 30_000,
                    attachments: Vec::new(),
                    error: None,
                    reply_to,
                    scheduled_run: None,
                    agent_completion: None,
                });
            }
        }

        // Seed opts.messages on bot-group-growth.
        if let Some(grp) = w
            .agents
            .groups
            .iter_mut()
            .find(|g| g.id == "bot-group-growth")
        {
            grp.messages.clear();
            let members = [("bot-sol", "Sol"), ("bot-vera", "Vera"), ("bot-mateo", "Mateo")];
            for i in 0..opts.messages {
                let (mid, mname) = members[i % members.len()];
                let sender = if i % 3 == 0 {
                    GroupSender::Owner
                } else {
                    GroupSender::Agent {
                        id: mid.into(),
                        name: mname.into(),
                        folder: "growth".into(),
                        avatar: AgentAvatar::default(),
                    }
                };
                let reply_to = (i > 4 && i % 9 == 0).then(|| format!("grp-msg-{:04}", i - 2));
                grp.messages.push(GroupMessage {
                    id: format!("grp-msg-{i:04}"),
                    sender,
                    text: format!(
                        "Group sync #{i}: coordinated **@bot-sol** and `@bot-vera` on release metric `{i}`."
                    ),
                    at: mh_fixtures::NOW_MS - ((opts.messages - i) as i64) * 20_000,
                    attachments: Vec::new(),
                    error: None,
                    reply_to,
                    scheduled_run: None,
                });
            }
        }

        // Seed 20 scheduled tasks across bots.
        for i in 0..20 {
            w.agents.scheduled_tasks.push(ScheduledTask {
                id: format!("perf-task-{i:02}"),
                name: format!("Scheduled check {i:02}"),
                prompt: "Run daily digest".into(),
                target: TaskTarget::Bot {
                    bot_id: format!("bot-extra-{:02}", (i % (opts.bots - 5)) + 5),
                },
                agent_profile: None,
                schedule: TaskSchedule {
                    preset: SchedulePreset::Daily,
                    minute: (i as u8 * 3) % 60,
                    hour: (9 + i as u8) % 24,
                    ..TaskSchedule::default()
                },
                enabled: true,
                notify: true,
                next_run_at: Some(mh_fixtures::NOW_MS + ((i as i64) + 1) * 3_600_000),
                last_run_at: None,
                runs: Vec::new(),
                created_at: mh_fixtures::NOW_MS - 86_400_000,
                updated_at: mh_fixtures::NOW_MS - 86_400_000,
            });
        }
    });

    state
}

fn heavy_runtime(opts: HeavyOpts) -> Runtime<AppState> {
    let state = heavy_bots_v2_state(opts);
    let mut rt = crate::app_with(state).headless_runtime(WINDOW, Env::new(true, 1.0));
    rt.set_wall_time(UNIX_EPOCH + Duration::from_secs(1_700_000_010));
    rt.frame(0.0);
    rt
}

fn percentile(sorted: &[f64], p: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let idx = ((sorted.len() as f64 - 1.0) * p).round() as usize;
    sorted[idx.min(sorted.len() - 1)]
}

fn simulate_1s(label: &str, opts: HeavyOpts) -> (usize, u64, f64, f64) {
    let mut rt = heavy_runtime(opts);
    // Warm up 1 tick
    if let Some(d) = rt.next_wake()
        && d.as_secs_f64() < 1.0
    {
        rt.frame(d.as_secs_f64());
    }
    let start_commit = rt.frame_damage().commit;
    let mut elapsed = 0.0_f64;
    let mut wakes = 0usize;
    let mut rebuilt_total = 0usize;
    let mut repainted_total = 0usize;
    let t0 = Instant::now();
    while elapsed < 1.0 && wakes < 400 {
        let rem = 1.0 - elapsed;
        let Some(next) = rt.next_wake() else {
            break;
        };
        let dt = next.as_secs_f64();
        if dt > rem {
            break;
        }
        let step = dt.max(0.001);
        rt.frame(step);
        elapsed += step;
        wakes += 1;
        let dmg = rt.frame_damage();
        rebuilt_total += dmg.rebuilt.len();
        repainted_total += dmg.repainted.len();
    }
    let wall_ms = t0.elapsed().as_secs_f64() * 1000.0;
    let commits = rt.frame_damage().commit - start_commit;
    let avg_rebuilt = if wakes > 0 {
        rebuilt_total as f64 / wakes as f64
    } else {
        0.0
    };
    let avg_repainted = if wakes > 0 {
        repainted_total as f64 / wakes as f64
    } else {
        0.0
    };
    println!(
        "BENCH wake_1s scenario={label} wakes={wakes} commits={commits} wall_ms={wall_ms:.2} avg_rebuilt={avg_rebuilt:.1} avg_repainted={avg_repainted:.1}"
    );
    (wakes, commits, wall_ms, avg_rebuilt)
}

#[test]
#[ignore]
fn perf_bench_1_wake_loop_1s() {
    simulate_1s("idle_250_done", HeavyOpts::default());
    simulate_1s(
        "invisible_chief_and_learning",
        HeavyOpts {
            chief_busy: true,
            learning_active_other_bot: true,
            ..HeavyOpts::default()
        },
    );
    simulate_1s(
        "1_active_bot_250_deployed",
        HeavyOpts {
            active_bots: 1,
            ..HeavyOpts::default()
        },
    );
    simulate_1s(
        "1_active_bot_2_active_dep_popover_open",
        HeavyOpts {
            active_bots: 1,
            active_deployed: 2,
            floating_open: true,
            ..HeavyOpts::default()
        },
    );
}

#[test]
#[ignore]
fn perf_bench_2_full_view_and_frame() {
    for (label, floating_open) in [("popover_closed", false), ("popover_open_250_rows", true)] {
        let mut rt = heavy_runtime(HeavyOpts {
            floating_open,
            frozen_now: true,
            ..HeavyOpts::default()
        });
        for _ in 0..3 {
            rt.invalidate();
            rt.frame(0.0);
        }
        let mut step_times = Vec::with_capacity(30);
        let mut frame_times = Vec::with_capacity(30);
        for _ in 0..30 {
            rt.invalidate();
            let t0 = Instant::now();
            rt.step_headless(0.0);
            step_times.push(t0.elapsed().as_secs_f64() * 1000.0);

            rt.invalidate();
            let t1 = Instant::now();
            rt.frame(0.0);
            frame_times.push(t1.elapsed().as_secs_f64() * 1000.0);
        }
        step_times.sort_by(f64::total_cmp);
        frame_times.sort_by(f64::total_cmp);
        println!(
            "BENCH full_view scenario={label} step_p50_ms={:.3} step_p95_ms={:.3} frame_p50_ms={:.3} frame_p95_ms={:.3}",
            percentile(&step_times, 0.5),
            percentile(&step_times, 0.95),
            percentile(&frame_times, 0.5),
            percentile(&frame_times, 0.95),
        );
    }
}

#[test]
#[ignore]
fn perf_bench_3_bot_chat_typing_50_chars() {
    let mut rt = heavy_runtime(HeavyOpts {
        frozen_now: true,
        ..HeavyOpts::default()
    });
    rt.click(drawer::COMPOSER_KEY);
    rt.frame(1.0 / 60.0);

    let sample = "Checking why bot chat typing lags with 250 agents!";
    let mut times = Vec::with_capacity(sample.len());
    let mut rebuilt_sum = 0usize;
    let mut repainted_sum = 0usize;
    let mut msg_rebuilds = 0usize;
    let mut sidebar_rebuilds = 0usize;
    for ch in sample.chars() {
        let mut s = String::new();
        s.push(ch);
        let t0 = Instant::now();
        rt.key(KeyEvent {
            key: Key::Text(s),
            mods: Mods::default(),
        });
        rt.frame(1.0 / 60.0);
        times.push(t0.elapsed().as_secs_f64() * 1000.0);
        let dmg = rt.frame_damage();
        rebuilt_sum += dmg.rebuilt.len();
        repainted_sum += dmg.repainted.len();
        msg_rebuilds += dmg
            .rebuilt
            .iter()
            .filter(|k| k.contains("agent-msg-"))
            .count();
        sidebar_rebuilds += dmg
            .rebuilt
            .iter()
            .filter(|k| k.contains("bots-v2-sidebar"))
            .count();
    }
    times.sort_by(f64::total_cmp);
    println!(
        "BENCH bot_typing_50chars p50_ms={:.3} p95_ms={:.3} max_ms={:.3} avg_rebuilt={:.1} avg_repainted={:.1} msg_rebuilds={} sidebar_rebuilds={}",
        percentile(&times, 0.5),
        percentile(&times, 0.95),
        times.last().copied().unwrap_or(0.0),
        rebuilt_sum as f64 / times.len() as f64,
        repainted_sum as f64 / times.len() as f64,
        msg_rebuilds,
        sidebar_rebuilds,
    );
}

#[test]
#[ignore]
fn perf_bench_4_group_chat_typing_50_chars() {
    let mut rt = heavy_runtime(HeavyOpts {
        frozen_now: true,
        ..HeavyOpts::default()
    });
    rt.update(|s, _| {
        s.panel.bots.joined = Some(JoinedSelection::BotGroup("bot-group-growth".into()));
    });
    rt.frame(1.0 / 60.0);
    rt.click("group-composer-input");
    rt.frame(1.0 / 60.0);

    let sample = "Checking why group chat typing lags with 250 pods!";
    let mut times = Vec::with_capacity(sample.len());
    let mut rebuilt_sum = 0usize;
    let mut repainted_sum = 0usize;
    for ch in sample.chars() {
        let mut s = String::new();
        s.push(ch);
        let t0 = Instant::now();
        rt.key(KeyEvent {
            key: Key::Text(s),
            mods: Mods::default(),
        });
        rt.frame(1.0 / 60.0);
        times.push(t0.elapsed().as_secs_f64() * 1000.0);
        let dmg = rt.frame_damage();
        rebuilt_sum += dmg.rebuilt.len();
        repainted_sum += dmg.repainted.len();
    }
    times.sort_by(f64::total_cmp);
    println!(
        "BENCH group_typing_50chars p50_ms={:.3} p95_ms={:.3} max_ms={:.3} avg_rebuilt={:.1} avg_repainted={:.1}",
        percentile(&times, 0.5),
        percentile(&times, 0.95),
        times.last().copied().unwrap_or(0.0),
        rebuilt_sum as f64 / times.len() as f64,
        repainted_sum as f64 / times.len() as f64,
    );
}

#[test]
#[ignore]
fn perf_bench_5_bot_switching_and_scroll() {
    let mut rt = heavy_runtime(HeavyOpts {
        frozen_now: true,
        ..HeavyOpts::default()
    });
    // Switch bot-sol <-> bot-vera 15x
    let mut switch_times = Vec::with_capacity(30);
    for i in 0..30 {
        let key = if i % 2 == 0 {
            "bots-v2-pin-bot-vera"
        } else {
            "bots-v2-pin-bot-sol"
        };
        let t0 = Instant::now();
        rt.click(key);
        rt.frame(1.0 / 60.0);
        switch_times.push(t0.elapsed().as_secs_f64() * 1000.0);
    }
    switch_times.sort_by(f64::total_cmp);

    // Scroll drawer-body 60 up + 60 down
    let body = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("drawer-body"))
        .expect("drawer-body");
    let cx = body.rect[0] + body.rect[2] * 0.5;
    let cy = body.rect[1] + body.rect[3] * 0.5;
    let mut scroll_times = Vec::with_capacity(120);
    for i in 0..120 {
        let dy = if i < 60 { 120.0 } else { -120.0 };
        let t0 = Instant::now();
        rt.wheel_xy(cx, cy, 0.0, dy);
        rt.frame(1.0 / 60.0);
        scroll_times.push(t0.elapsed().as_secs_f64() * 1000.0);
    }
    scroll_times.sort_by(f64::total_cmp);

    println!(
        "BENCH bot_switch p50_ms={:.3} p95_ms={:.3} max_ms={:.3}",
        percentile(&switch_times, 0.5),
        percentile(&switch_times, 0.95),
        switch_times.last().copied().unwrap_or(0.0),
    );
    println!(
        "BENCH chat_scroll_120steps p50_ms={:.3} p95_ms={:.3} max_ms={:.3}",
        percentile(&scroll_times, 0.5),
        percentile(&scroll_times, 0.95),
        scroll_times.last().copied().unwrap_or(0.0),
    );
}

#[test]
#[ignore]
fn perf_bench_6_hover_popover_and_chat() {
    // Popover hover storm across 20 rows
    let mut rt = heavy_runtime(HeavyOpts {
        floating_open: true,
        frozen_now: true,
        ..HeavyOpts::default()
    });
    let rows: Vec<[f32; 4]> = rt
        .elements()
        .into_iter()
        .filter(|e| {
            e.key
                .as_deref()
                .is_some_and(|k| k.starts_with("bots-v2-floating-agent-"))
                && e.rect[2] > 0.0
                && e.rect[3] > 0.0
        })
        .take(15)
        .map(|e| e.rect)
        .collect();
    let start_commit = rt.frame_damage().commit;
    let mut hover_times = Vec::new();
    for rect in &rows {
        let t0 = Instant::now();
        rt.pointer_move(rect[0] + rect[2] * 0.5, rect[1] + rect[3] * 0.5);
        rt.frame(1.0 / 60.0);
        hover_times.push(t0.elapsed().as_secs_f64() * 1000.0);
    }
    let commits = rt.frame_damage().commit - start_commit;
    hover_times.sort_by(f64::total_cmp);
    println!(
        "BENCH hover_floating_popover rows={} commits={} p50_ms={:.3} p95_ms={:.3}",
        rows.len(),
        commits,
        percentile(&hover_times, 0.5),
        percentile(&hover_times, 0.95),
    );
}

#[test]
fn idle_and_invisible_background_state_schedule_zero_wakes() {
    let (idle_wakes, idle_commits, _, _) = simulate_1s(
        "test_idle",
        HeavyOpts {
            bots: 8,
            deployed: 60,
            messages: 40,
            ..HeavyOpts::default()
        },
    );
    assert_eq!(idle_wakes, 0, "idle bots_v2 must schedule zero wakes");
    assert_eq!(idle_commits, 0);

    let (hidden_wakes, hidden_commits, _, _) = simulate_1s(
        "test_invisible_bg",
        HeavyOpts {
            bots: 8,
            deployed: 60,
            messages: 40,
            chief_busy: true,
            learning_active_other_bot: true,
            ..HeavyOpts::default()
        },
    );
    assert_eq!(
        hidden_wakes, 0,
        "hidden chief/other-bot learning must not wake bots_v2"
    );
    assert_eq!(hidden_commits, 0);
}

#[test]
fn active_bot_wake_rate_is_bounded_and_coalesced() {
    let (wakes, commits, _, _) = simulate_1s(
        "test_active_bot_1s",
        HeavyOpts {
            bots: 8,
            deployed: 60,
            messages: 40,
            active_bots: 1,
            ..HeavyOpts::default()
        },
    );
    assert!(
        (8..=16).contains(&wakes),
        "coalesced 12.5 Hz avatar+spinner ticks must stay bounded (got {wakes} wakes/s)"
    );
    assert_eq!(
        commits, 0,
        "live avatar/spinner ticks must not trigger full view commits"
    );
}

#[test]
fn bot_chat_typing_memoizes_sidebar_and_historical_messages() {
    let mut rt = heavy_runtime(HeavyOpts {
        bots: 12,
        deployed: 60,
        messages: 100,
        frozen_now: true,
        ..HeavyOpts::default()
    });
    rt.click(drawer::COMPOSER_KEY);
    rt.frame(1.0 / 60.0);

    let mut msg_rebuilds = 0usize;
    let mut sidebar_row_rebuilds = 0usize;
    for ch in "hello world".chars() {
        rt.key(KeyEvent {
            key: Key::Text(ch.to_string()),
            mods: Mods::default(),
        });
        rt.frame(1.0 / 60.0);
        let dmg = rt.frame_damage();
        msg_rebuilds += dmg
            .rebuilt
            .iter()
            .filter(|k| k.contains("agent-msg-"))
            .count();
        sidebar_row_rebuilds += dmg
            .rebuilt
            .iter()
            .filter(|k| k.contains("bots-v2-row-") || k.contains("bots-v2-pin-"))
            .count();
    }
    assert_eq!(
        msg_rebuilds, 0,
        "typing must not rebuild historical messages"
    );
    assert_eq!(
        sidebar_row_rebuilds, 0,
        "typing must not rebuild memoized left sidebar rows"
    );
    assert!(rt.duplicate_keys().is_empty());
}

#[test]
fn floating_deployed_agents_popover_virtualizes_large_lists_without_hover_state() {
    let mut rt = heavy_runtime(HeavyOpts {
        bots: 8,
        deployed: 120,
        messages: 20,
        floating_open: true,
        frozen_now: true,
        ..HeavyOpts::default()
    });
    let row_els: Vec<[f32; 4]> = rt
        .elements()
        .into_iter()
        .filter(|e| {
            e.key
                .as_deref()
                .is_some_and(|k| k.starts_with("bots-v2-floating-agent-row-"))
        })
        .map(|e| e.rect)
        .collect();
    assert!(
        !row_els.is_empty() && row_els.len() < 40,
        "120-row popover must virtualize offscreen items (materialized {})",
        row_els.len()
    );
    for rect in row_els.iter().take(5) {
        rt.pointer_move(rect[0] + rect[2] * 0.5, rect[1] + rect[3] * 0.5);
        rt.frame(1.0 / 60.0);
    }
    assert!(
        rt.state.panel.bots.floating_agents_hovered.is_none(),
        "popover hover must stay visual without mutating AppState"
    );
    assert!(rt.duplicate_keys().is_empty());
}
