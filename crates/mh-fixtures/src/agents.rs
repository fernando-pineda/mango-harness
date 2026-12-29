use mh_i18n::Lang;
use mh_protocol::UnixMs;
use mh_protocol::agents::{
    Agent, AgentAvatar, AgentMessage, AgentMessageSender, BotConfig, BotMemory, DiffLine, FileDiff,
    Gate, GateFact, Group, GroupMessage, GroupSender, Inspector, LineKind, MemorySource,
    PullRequest, RunStatus, SchedulePreset, ScheduledRunNotice, ScheduledTask, Shot, State, Status,
    TaskRun, TaskSchedule, TaskTarget, ToolCall, ToolCallStatus, VisualEvidence,
};
use mh_protocol::chat::{ActivityKind, ChiefActivity};

use crate::NOW_MS;

const CHECKOUT_ANSWER: &str = "El botón ya queda dentro de la pantalla a **390 px**.\n\n\
    - `checkout.css`: el contenedor deja de tener ancho fijo.\n\
    - `Checkout.tsx`: el botón ocupa todo el ancho en móvil.\n\n\
    Pasaron las 14 pruebas. ¿Quieres que haga lo mismo en el carrito?";
const SOCKET_ANSWER: &str = "## Socket de recarga en vivo\n\n\
    El socket se cerraba al suspender el equipo y nadie lo abría otra vez.\n\n\
    | Caso | Antes | Ahora |\n\
    |---|---|---|\n\
    | Suspender y volver | Sin recarga | Vuelve en 1 s |\n\
    | Servidor reiniciado | Sin recarga | Vuelve en 2 s |\n\n\
    ```sh\nnpm test -- socket\n```\n\n\
    Encontré algo más: `GET /../server.js` devuelve archivos fuera de `public/`. No lo toqué.";

pub fn demo(lang: Lang) -> State {
    let mut agents = vec![
            Agent {
                task: "Fix checkout button on 390px".into(),
                output: "PR #482 · img".into(),
                answer: CHECKOUT_ANSWER.into(),
                inspector: Some(Inspector::Visual(Box::new(checkout_evidence()))),
                ..done("tito", "Tito", "#8ecda3", "medstone-web", "google", 41)
            },
            Agent {
                task: "Idempotent webhook retry".into(),
                output: "PR #219".into(),
                answer: "El reintento ya es idempotente. Está en el **PR #219**.".into(),
                approved: true,
                inspector: Some(Inspector::Pr(webhook_pr())),
                ..done("brisa", "Brisa", "#f2a18f", "aspire-api", "anthropic", 72)
            },
            Agent {
                task: "RLS migration policies".into(),
                status: Status::Gate,
                output: "SQL review".into(),
                inspector: Some(Inspector::Gate(rls_gate())),
                ..agent("nori", "Nori", "#78c4bc", "shield", "openai", 165)
            },
            Agent {
                task: "Android release build".into(),
                progress: Some(78),
                output: "78%".into(),
                activity: Some(ChiefActivity {
                    kind: ActivityKind::Running,
                    target: Some("gradle assembleRelease".into()),
                }),
                messages: vec![
                    AgentMessage {
                        id: "milo-1".into(),
                        sender: AgentMessageSender::Chief,
                        text: "Build the signed Android release bundle and check APK signatures.".into(),
                        at: seconds_ago(198),
                        attachments: Vec::new(),
                        error: None,
                        scheduled_run: None,
                    },
                    AgentMessage {
                        id: "milo-2".into(),
                        sender: AgentMessageSender::Agent,
                        text: "Compiling release bundle in worktree. Duna is verifying Gradle outputs and Rolo checked the APK signature.".into(),
                        at: seconds_ago(90),
                        attachments: Vec::new(),
                        error: None,
                        scheduled_run: None,
                    },
                ],
                tool_calls: vec![
                    ToolCall {
                        id: "milo-tc-1".into(),
                        kind: ActivityKind::Reading,
                        title: "read_file".into(),
                        target: Some("build.gradle.kts".into()),
                        targets: vec!["build.gradle.kts".into(), "signing.properties".into()],
                        detail: None,
                        status: ToolCallStatus::Done,
                        started_at: seconds_ago(182),
                        finished_at: Some(seconds_ago(179)),
                        after_message: Some("milo-1".into()),
                    },
                    ToolCall {
                        id: "milo-tc-2".into(),
                        kind: ActivityKind::Running,
                        title: "run_command".into(),
                        target: Some("gradle assembleRelease".into()),
                        targets: Vec::new(),
                        detail: Some("./gradlew :app:bundleRelease --stacktrace".into()),
                        status: ToolCallStatus::Running,
                        started_at: seconds_ago(75),
                        finished_at: None,
                        after_message: Some("milo-2".into()),
                    },
                ],
                inspector: note(
                    "Milo está compilando el bundle de release de Android en su worktree. El avance y la salida quedan fuera de la conversación.",
                ),
                ..agent("milo", "Milo", "#86c6e8", "kinal-app", "google", 198)
            },
            Agent {
                task: "Gradle bundle check".into(),
                parent: Some("milo".into()),
                activity: Some(ChiefActivity {
                    kind: ActivityKind::Running,
                    target: Some("bundletool validate".into()),
                }),
                ..agent("duna", "Duna", "#f0c97a", "kinal-app", "google", 74)
            },
            Agent {
                task: "Verify APK signatures".into(),
                parent: Some("milo".into()),
                ..done("rolo", "Rolo", "#9ccfa9", "kinal-app", "google", 42)
            },
            Agent {
                task: "Query index optimization".into(),
                progress: Some(62),
                output: "62%".into(),
                activity: Some(ChiefActivity {
                    kind: ActivityKind::Reading,
                    target: Some("migrations/0014_indexes.sql".into()),
                }),
                inspector: note(
                    "Sora está comparando planes de ejecución para elegir el índice compuesto de la consulta principal.",
                ),
                ..agent("sora", "Sora", "#b4a0e2", "medstone-back", "anthropic", 124)
            },
            Agent {
                task: "EXPLAIN query plans".into(),
                parent: Some("sora".into()),
                ..agent("vera", "Vera", "#c9a6e6", "medstone-back", "anthropic", 58)
            },
            Agent {
                task: "Live reload socket fix".into(),
                output: "PR #304".into(),
                answer: SOCKET_ANSWER.into(),
                tool_calls: vec![
                    ToolCall {
                        id: "paco-tc-1".into(),
                        kind: ActivityKind::Reading,
                        title: "read_file".into(),
                        target: Some("socket.ts".into()),
                        targets: vec!["socket.ts".into(), "server.js".into()],
                        detail: None,
                        status: ToolCallStatus::Done,
                        started_at: seconds_ago(48),
                        finished_at: Some(seconds_ago(45)),
                        after_message: None,
                    },
                    ToolCall {
                        id: "paco-tc-2".into(),
                        kind: ActivityKind::Editing,
                        title: "edit_file".into(),
                        target: Some("socket.ts".into()),
                        targets: vec!["socket.ts".into()],
                        detail: Some("Reconnect WebSocket on visibilitychange and wake".into()),
                        status: ToolCallStatus::Done,
                        started_at: seconds_ago(38),
                        finished_at: Some(seconds_ago(30)),
                        after_message: None,
                    },
                    ToolCall {
                        id: "paco-tc-3".into(),
                        kind: ActivityKind::Running,
                        title: "run_command".into(),
                        target: Some("npm test".into()),
                        targets: Vec::new(),
                        detail: Some("npm test -- socket".into()),
                        status: ToolCallStatus::Done,
                        started_at: seconds_ago(24),
                        finished_at: Some(seconds_ago(12)),
                        after_message: None,
                    },
                ],
                inspector: note(
                    "Paco terminó el arreglo del socket de recarga en vivo y lo dejó listo para revisar.",
                ),
                ..done("paco", "Paco", "#f1ae87", "mango", "opencode", 54)
            },
            Agent {
                task: "Audit table empty state".into(),
                output: "img ready".into(),
                inspector: note(
                    "Kira terminó la evidencia visual del estado vacío de la tabla de auditoría.",
                ),
                ..done("kira", "Kira", "#f1a0bb", "shield-ui", "opencode", 89)
            },
            Agent {
                task: "Rotate DKIM selector keys".into(),
                status: Status::Planning,
                output: "plan.md".into(),
                inspector: note(
                    "Beto está armando el plan de rotación antes de tocar los selectores DKIM.",
                ),
                ..agent("beto", "Beto", "#eed38a", "aspire-mail", "openai", 18)
            },
            Agent {
                task: "Daily summary widget".into(),
                output: "PR #307".into(),
                answer: "El widget de resumen diario está en el **PR #307**.".into(),
                inspector: note("Luma terminó el widget de resumen diario y su PR está listo."),
                ..done("luma", "Luma", "#7cd5d7", "mango-ios", "google", 107)
            },
            Agent {
                task: "Simplify onboarding flow".into(),
                progress: Some(34),
                output: "34%".into(),
                activity: Some(ChiefActivity {
                    kind: ActivityKind::Editing,
                    target: Some("Onboarding.tsx".into()),
                }),
                inspector: note(
                    "Nico está simplificando el onboarding de Kinal web en su worktree.",
                ),
                ..agent("nico", "Nico", "#c4dd85", "kinal-web", "opencode", 62)
            },
            Agent {
                task: "Audit 7-day CPA cohort SQL".into(),
                parent: Some("bot-sol".into()),
                progress: Some(65),
                output: "65%".into(),
                activity: Some(ChiefActivity {
                    kind: ActivityKind::Reading,
                    target: Some("sql/cpa_cohorts.sql".into()),
                }),
                inspector: note(
                    "Koda está validando los cohortes de CPA a 7 días para Sol.",
                ),
                ..agent("sol-koda", "Koda", "#86c6e8", "sonata", "anthropic", 52)
            },
            Agent {
                task: "Compare creative CTR hooks".into(),
                parent: Some("bot-sol".into()),
                progress: Some(40),
                output: "40%".into(),
                activity: Some(ChiefActivity {
                    kind: ActivityKind::Running,
                    target: Some("meta-ads-metrics".into()),
                }),
                inspector: note(
                    "Rina está comparando CTR y frecuencia por variante creativa para Sol.",
                ),
                ..agent("sol-rina", "Rina", "#b4a0e2", "sonata", "google", 31)
            },
        ];
    let mut groups: Vec<Group> = Vec::new();
    agents.extend(demo_bots(lang));
    groups.extend(demo_bot_groups(lang));
    State {
        agents,
        groups,
        scheduled_tasks: demo_scheduled_tasks(lang),
        pinned_bots_order: Vec::new(),
        unpinned_bots_order: Vec::new(),
    }
}

fn agent(id: &str, name: &str, color: &str, folder: &str, provider: &str, seconds: i64) -> Agent {
    Agent {
        id: id.into(),
        name: name.into(),
        folder: folder.into(),
        provider: provider.into(),
        model: None,
        effort: None,
        task: String::new(),
        status: Status::Running,
        started_at: seconds_ago(seconds),
        finished_at: None,
        progress: None,
        output: String::new(),
        answer: String::new(),
        approved: false,
        parent: None,
        avatar: AgentAvatar {
            shape: id.into(),
            color: color.into(),
        },
        inspector: None,
        profile_id: None,
        group: None,
        activity: None,
        plan: Vec::new(),
        archived: false,
        recovered: false,
        messages: Vec::new(),
        tool_calls: Vec::new(),
        bot: None,
    }
}

fn done(id: &str, name: &str, color: &str, folder: &str, provider: &str, seconds: i64) -> Agent {
    Agent {
        status: Status::Done,
        finished_at: Some(NOW_MS),
        archived: true,
        ..agent(id, name, color, folder, provider, seconds)
    }
}

fn seconds_ago(seconds: i64) -> UnixMs {
    NOW_MS - seconds * 1000
}

fn note(text: &str) -> Option<Inspector> {
    Some(Inspector::Task { note: text.into() })
}

fn hunk(text: &str) -> DiffLine {
    line(LineKind::Hunk, None, None, text)
}

fn ctx(old: u32, new: u32, text: &str) -> DiffLine {
    line(LineKind::Context, Some(old), Some(new), text)
}

fn add(new: u32, text: &str) -> DiffLine {
    line(LineKind::Add, None, Some(new), text)
}

fn del(old: u32, text: &str) -> DiffLine {
    line(LineKind::Del, Some(old), None, text)
}

fn line(kind: LineKind, old_no: Option<u32>, new_no: Option<u32>, text: &str) -> DiffLine {
    DiffLine {
        kind,
        old_no,
        new_no,
        text: text.into(),
    }
}

fn file(path: &str, additions: u32, deletions: u32, lines: Vec<DiffLine>) -> FileDiff {
    FileDiff {
        path: path.into(),
        additions,
        deletions,
        lines,
    }
}

fn webhook_pr() -> PullRequest {
    PullRequest {
        number: 219,
        title: "Webhook idempotente".into(),
        url: "https://github.com/aspire/aspire-api/pull/219".into(),
        branch: "fix/webhook-idempotency".into(),
        base: "main".into(),
        additions: 84,
        deletions: 31,
        checks_passed: 9,
        checks_total: 9,
        mergeable: Some(true),
        updated_at: seconds_ago(60),
        files: vec![
            file(
                "src/webhooks/handle.ts",
                38,
                19,
                vec![
                    hunk("@@ -43,3 +43,6 @@"),
                    del(
                        43,
                        "  await db.insert(webhookEvents).values({ id: event.id, type: event.type })",
                    ),
                    del(44, "  await fulfill(await findOrder(meta.orderId), event)"),
                    add(43, "  const claimed = await db.insert(webhookEvents)"),
                    add(
                        44,
                        "    .values({ id: event.id, type: event.type }).onConflictDoNothing()",
                    ),
                    add(45, "    .returning({ id: webhookEvents.id })"),
                    add(46, "  if (!claimed.length) return ok({ duplicate: true })"),
                    add(47, "  await fulfill(await findOrder(meta.orderId), event)"),
                    ctx(45, 48, "  return ok({ received: true })"),
                ],
            ),
            file(
                "db/migrations/0007_webhook_events.sql",
                28,
                4,
                vec![
                    hunk("@@ -0,0 +1,6 @@"),
                    add(1, "create table webhook_events ("),
                    add(2, "  id text primary key,"),
                    add(3, "  type text not null,"),
                    add(4, "  received_at timestamptz not null default now()"),
                    add(5, ");"),
                    add(
                        6,
                        "create index webhook_events_received_idx on webhook_events (received_at);",
                    ),
                ],
            ),
            file(
                "tests/webhook.retry.test.ts",
                18,
                8,
                vec![
                    hunk("@@ -18,3 +18,5 @@"),
                    del(18, "  await post(event)"),
                    del(19, "  expect(fulfill).toHaveBeenCalledTimes(2)"),
                    add(18, "  await post(event)"),
                    add(19, "  await post(event)"),
                    add(20, "  expect(fulfill).toHaveBeenCalledTimes(1)"),
                    add(
                        21,
                        "  expect(res.body).toEqual({ ok: true, duplicate: true })",
                    ),
                    ctx(20, 22, "})"),
                ],
            ),
        ],
    }
}

fn checkout_evidence() -> VisualEvidence {
    VisualEvidence {
        title: "Checkout móvil a 390px".into(),
        summary: "El CTA y el total quedan dentro de la rejilla en el viewport de 390px.".into(),
        before: Some(Shot {
            label: "offset 32px".into(),
            caption: "El CTA se sale del viewport y el total queda desalineado.".into(),
            path: "demo:checkout-before".into(),
            width: 390,
            height: 844,
        }),
        after: Shot {
            label: "0px".into(),
            caption: "CTA a ancho completo, total y formulario en su rejilla.".into(),
            path: "demo:checkout-after".into(),
            width: 390,
            height: 844,
        },
        notes: vec!["viewport 390×844".into(), "sin overflow horizontal".into()],
        pr: Some(PullRequest {
            number: 482,
            title: "Checkout móvil a 390px".into(),
            url: "https://github.com/medstone/medstone-web/pull/482".into(),
            branch: "fix/checkout-390".into(),
            base: "main".into(),
            additions: 46,
            deletions: 12,
            checks_passed: 14,
            checks_total: 14,
            mergeable: Some(true),
            updated_at: seconds_ago(60),
            files: Vec::new(),
        }),
        files_changed: 3,
        checks_passed: 14,
        checks_total: 14,
    }
}

fn fact(text: &str, warn: bool) -> GateFact {
    GateFact {
        text: text.into(),
        warn,
    }
}

fn rls_gate() -> Gate {
    Gate {
        id: "gate-rls-audit".into(),
        title: "Políticas RLS para auditoría".into(),
        summary: "Activa RLS en `audit_events` y `audit_exports` y añade tres políticas por organización. Sin cambios destructivos.".into(),
        facts: vec![
            fact("2 tablas con RLS", false),
            fact("3 políticas nuevas", false),
            fact("1 política permisiva eliminada", true),
            fact(
                "audit_exports no tiene política de DELETE y no se añadió: hasta decidir quién borra, solo service_role puede borrar exportaciones, y las de más de 90 días se quedan en la tabla",
                true,
            ),
        ],
        files: vec![file(
            "supabase/migrations/20261221_rls_audit.sql",
            17,
            1,
            vec![
                hunk("@@ -3,1 +3,17 @@"),
                del(
                    3,
                    r#"create policy "audit_read_all" on public.audit_events for select using (true);"#,
                ),
                add(3, "alter table public.audit_events enable row level security;"),
                add(4, "alter table public.audit_exports enable row level security;"),
                add(5, ""),
                add(6, r#"create policy "audit_events_select_org""#),
                add(7, "  on public.audit_events for select"),
                add(8, "  to authenticated"),
                add(9, "  using (org_id = (select auth.jwt() ->> 'org_id'));"),
                add(10, ""),
                add(11, r#"create policy "audit_exports_select_org""#),
                add(12, "  on public.audit_exports for select"),
                add(13, "  to authenticated"),
                add(14, "  using (org_id = (select auth.jwt() ->> 'org_id'));"),
                add(15, ""),
                add(16, r#"create policy "audit_insert_service""#),
                add(17, "  on public.audit_events for insert"),
                add(18, "  to service_role"),
                add(19, "  with check (org_id is not null);"),
            ],
        )],
        requested_at: NOW_MS,
    }
}

fn demo_bots(lang: Lang) -> Vec<Agent> {
    let es = lang == Lang::Es;
    let sol_msg_1 = if es {
        "Ayer Sonata gastó **$217.87 MXN** y trajo **4 registros** (CPA $54.47). Se iniciaron 3 checkouts y ninguno se pagó; los tres expiraron. Hoy los ads van más rápido: $188.70 a las 15:30.\n\n- CPA 13% abajo del promedio de 7 días.\n- 6 cuentas nuevas hoy, 0 pedidos.\n- Frecuencia 1.71 en el anuncio de cumpleaños: fatiga creativa."
    } else {
        "Yesterday Sonata spent **$217.87 MXN** and brought **4 registrations** (CPA $54.47). Three checkouts were started and none were paid; all three expired. Today's ads are pacing faster: $188.70 by 15:30.\n\n- CPA 13% below the 7-day average.\n- 6 new accounts today, 0 orders.\n- Frequency 1.71 on the birthday ad: creative fatigue."
    };
    let owner_ask = if es {
        "¿Hay algo que deba ver primero?"
    } else {
        "Anything I should look at first?"
    };
    let sol_answer = if es {
        "Sí: el checkout. Con 6 registros hoy y 0 pagos, revisaría la preselección de $349 y el aviso vencido de OXXO antes de tocar presupuestos."
    } else {
        "Yes: checkout. With 6 signups today and 0 payments, I'd review the $349 preselection and the expired OXXO notice before touching budgets."
    };
    let sol_memories = if es {
        vec![
            BotMemory {
                id: "sol-mem-1".into(),
                text: "Sonata es la app de canciones personalizadas de Nougat; el sitio vive en sonata.bynougat.com.".into(),
                source: MemorySource::Bot,
                category: mh_protocol::learning::Category::Lesson,
                from_agent: Some("Investigador".into()),
                created_at: NOW_MS - 2 * 86_400_000,
                updated_at: NOW_MS - 2 * 86_400_000,
            },
            BotMemory {
                id: "sol-mem-2".into(),
                text: "La cuenta activa de Meta Ads es act_1852365662292955 (MXN, America/Merida); la otra cuenta está vacía.".into(),
                source: MemorySource::Bot,
                category: mh_protocol::learning::Category::Decision,
                from_agent: Some("Analista Ads".into()),
                created_at: NOW_MS - 3 * 86_400_000,
                updated_at: NOW_MS - 3 * 86_400_000,
            },
            BotMemory {
                id: "sol-mem-3".into(),
                text: "El embudo de Sonata cobra en /s/credits; los packs son $149, $349 y $799 MXN.".into(),
                source: MemorySource::Bot,
                category: mh_protocol::learning::Category::Lesson,
                from_agent: None,
                created_at: NOW_MS - 4 * 86_400_000,
                updated_at: NOW_MS - 4 * 86_400_000,
            },
            BotMemory {
                id: "sol-mem-4".into(),
                text: "El owner prefiere respuestas cortas, en español, sin jerga y con tablas cuando ayudan.".into(),
                source: MemorySource::Owner,
                category: mh_protocol::learning::Category::Decision,
                from_agent: None,
                created_at: NOW_MS - 6 * 86_400_000,
                updated_at: NOW_MS - 6 * 86_400_000,
            },
            BotMemory {
                id: "sol-mem-5".into(),
                text: "No pausar ad sets sin validar CPA en ventana móvil de 7 días.".into(),
                source: MemorySource::Owner,
                category: mh_protocol::learning::Category::AvoidedMistake,
                from_agent: Some("Analista Ads".into()),
                created_at: NOW_MS - 7 * 86_400_000,
                updated_at: NOW_MS - 7 * 86_400_000,
            },
        ]
    } else {
        vec![
            BotMemory {
                id: "sol-mem-1".into(),
                text: "Sonata is Nougat's personalized song app; the site lives at sonata.bynougat.com.".into(),
                source: MemorySource::Bot,
                category: mh_protocol::learning::Category::Lesson,
                from_agent: Some("Researcher".into()),
                created_at: NOW_MS - 2 * 86_400_000,
                updated_at: NOW_MS - 2 * 86_400_000,
            },
            BotMemory {
                id: "sol-mem-2".into(),
                text: "The active Meta Ads account is act_1852365662292955 (MXN, America/Merida); the other account is empty.".into(),
                source: MemorySource::Bot,
                category: mh_protocol::learning::Category::Decision,
                from_agent: Some("Paid Ads Analyst".into()),
                created_at: NOW_MS - 3 * 86_400_000,
                updated_at: NOW_MS - 3 * 86_400_000,
            },
            BotMemory {
                id: "sol-mem-3".into(),
                text: "Sonata's funnel charges in /s/credits; packs are $149, $349 and $799 MXN.".into(),
                source: MemorySource::Bot,
                category: mh_protocol::learning::Category::Lesson,
                from_agent: None,
                created_at: NOW_MS - 4 * 86_400_000,
                updated_at: NOW_MS - 4 * 86_400_000,
            },
            BotMemory {
                id: "sol-mem-4".into(),
                text: "The owner prefers short answers, without jargon and with tables when they help.".into(),
                source: MemorySource::Owner,
                category: mh_protocol::learning::Category::Decision,
                from_agent: None,
                created_at: NOW_MS - 6 * 86_400_000,
                updated_at: NOW_MS - 6 * 86_400_000,
            },
            BotMemory {
                id: "sol-mem-5".into(),
                text: "Never pause ad sets without checking CPA over a 7-day rolling window.".into(),
                source: MemorySource::Owner,
                category: mh_protocol::learning::Category::AvoidedMistake,
                from_agent: Some("Paid Ads Analyst".into()),
                created_at: NOW_MS - 7 * 86_400_000,
                updated_at: NOW_MS - 7 * 86_400_000,
            },
        ]
    };
    let sol_wiki = vec![
        mh_protocol::agents::BotWikiEntry {
            id: "sol-wiki-1".into(),
            title: if es {
                "Playbook de crecimiento · #sonata"
            } else {
                "Growth Playbook · #sonata"
            }
            .into(),
            content: if es {
                "Reglas de CPA objetivo ($50 MXN), revisión de embudo diario y cadencia semanal de hooks."
            } else {
                "CPA guardrails ($50 MXN target), daily funnel review, and weekly hook cadence."
            }
            .into(),
            updated_by: Some(if es { "Analista Ads" } else { "Paid Ads Analyst" }.into()),
            created_at: NOW_MS - 5 * 86_400_000,
            updated_at: NOW_MS - 2_520_000,
        },
        mh_protocol::agents::BotWikiEntry {
            id: "sol-wiki-2".into(),
            title: if es {
                "Mensajes y pruebas verificadas"
            } else {
                "Verified Messaging & Proof Points"
            }
            .into(),
            content: if es {
                "Packs de créditos vigentes ($149 / $349 / $799 MXN), lista de activos y citas aprobadas."
            } else {
                "Current credit packs ($149 / $349 / $799 MXN), asset checklist, and approved quotes."
            }
            .into(),
            updated_by: Some("Builder".into()),
            created_at: NOW_MS - 4 * 86_400_000,
            updated_at: NOW_MS - 7_200_000,
        },
    ];

    vec![
        Agent {
            id: "bot-sol".into(),
            name: "Sol".into(),
            folder: "sonata".into(),
            provider: "google".into(),
            model: Some("gemini-3-pro".into()),
            effort: Some("high".into()),
            task: if es {
                "Analista de crecimiento"
            } else {
                "Growth analyst"
            }
            .into(),
            status: Status::Done,
            started_at: NOW_MS - 7 * 86_400_000,
            finished_at: Some(NOW_MS - 600_000),
            progress: None,
            output: String::new(),
            answer: sol_answer.into(),
            approved: false,
            parent: None,
            avatar: AgentAvatar {
                shape: "flower".into(),
                color: "#b494f0".into(),
            },
            inspector: None,
            profile_id: None,
            group: None,
            activity: None,
            plan: Vec::new(),
            archived: false,
            recovered: false,
            messages: vec![
                AgentMessage {
                    id: "sol-rn-1".into(),
                    sender: AgentMessageSender::Chief,
                    text: String::new(),
                    at: NOW_MS - 5_400_000,
                    attachments: Vec::new(),
                    error: None,
                    scheduled_run: Some(ScheduledRunNotice {
                        task_id: "task-sol-morning".into(),
                        task_name: if es {
                            "Resumen matutino"
                        } else {
                            "Morning recap"
                        }
                        .into(),
                        run_id: "run-sol-1".into(),
                        at: NOW_MS - 5_400_000,
                        status: RunStatus::Done,
                    }),
                },
                AgentMessage {
                    id: "sol-m1".into(),
                    sender: AgentMessageSender::Agent,
                    text: sol_msg_1.into(),
                    at: NOW_MS - 5_280_000,
                    attachments: Vec::new(),
                    error: None,
                    scheduled_run: None,
                },
                AgentMessage {
                    id: "sol-m2".into(),
                    sender: AgentMessageSender::Owner,
                    text: owner_ask.into(),
                    at: NOW_MS - 5_160_000,
                    attachments: Vec::new(),
                    error: None,
                    scheduled_run: None,
                },
                AgentMessage {
                    id: "sol-m3".into(),
                    sender: AgentMessageSender::Agent,
                    text: sol_answer.into(),
                    at: NOW_MS - 5_100_000,
                    attachments: Vec::new(),
                    error: None,
                    scheduled_run: None,
                },
            ],
            tool_calls: Vec::new(),
            bot: Some(BotConfig {
                role: if es {
                    "Analista de crecimiento"
                } else {
                    "Growth analyst"
                }
                .into(),
                soul: if es {
                    "Directa, curiosa y breve. Explica con datos y sin rodeos; avisa primero lo que requiere acción y nunca inventa cifras."
                } else {
                    "Direct, curious and brief. Explains with data and without fluff; flags what needs action first and never invents numbers."
                }
                .into(),
                instructions: String::new(),
                rules: if es {
                    "1. Valida el CPA en ventana móvil de 7 días antes de recomendar recortes.\n2. Coordina directo con @Vera y @Mateo cuando falten datos o creativos."
                } else {
                    "1. Always verify paid ad CPA across a 7-day rolling window before recommending budget cuts.\n2. Coordinate directly with @Vera and @Mateo whenever data or creative validation is needed."
                }
                .into(),
                expression: "neutral".into(),
                notifications: true,
                paused: false,
                pinned: true,
                self_learning: true,
                override_local_setup: true,
                memories: sol_memories,
                wiki: sol_wiki,
            }),
        },
        Agent {
            id: "bot-vera".into(),
            name: "Vera".into(),
            folder: "sonata".into(),
            provider: "anthropic".into(),
            model: Some("claude-haiku-4-5".into()),
            effort: Some("medium".into()),
            task: "Media buyer".into(),
            status: Status::Done,
            started_at: NOW_MS - 5 * 86_400_000,
            finished_at: Some(NOW_MS - 3_600_000),
            progress: None,
            output: String::new(),
            answer: String::new(),
            approved: false,
            parent: None,
            avatar: AgentAvatar {
                shape: "petal".into(),
                color: "#d4ed95".into(),
            },
            inspector: None,
            profile_id: None,
            group: None,
            activity: None,
            plan: Vec::new(),
            archived: false,
            recovered: false,
            messages: Vec::new(),
            tool_calls: Vec::new(),
            bot: Some(BotConfig {
                role: "Media buyer".into(),
                soul: if es {
                    "Analítica y enfocada en ROAS y CPA."
                } else {
                    "Analytical and focused on ROAS and CPA."
                }
                .into(),
                instructions: String::new(),
                expression: "focused".into(),
                notifications: true,
                paused: false,
                pinned: true,
                ..BotConfig::default()
            }),
        },
        Agent {
            id: "bot-mateo".into(),
            name: "Mateo".into(),
            folder: "sonata".into(),
            provider: "opencode".into(),
            model: Some("deepseek/v4.1".into()),
            effort: Some("high".into()),
            task: if es {
                "Guionista y creativos"
            } else {
                "Copy & creatives"
            }
            .into(),
            status: Status::Running,
            started_at: NOW_MS - 4 * 86_400_000,
            finished_at: None,
            progress: None,
            output: String::new(),
            answer: String::new(),
            approved: false,
            parent: None,
            avatar: AgentAvatar {
                shape: "cloud".into(),
                color: "#f8c48d".into(),
            },
            inspector: None,
            profile_id: None,
            group: None,
            activity: Some(ChiefActivity {
                kind: ActivityKind::Editing,
                target: Some(if es { "3 hooks nuevos" } else { "3 new hooks" }.into()),
            }),
            plan: Vec::new(),
            archived: false,
            recovered: false,
            messages: Vec::new(),
            tool_calls: Vec::new(),
            bot: Some(BotConfig {
                role: if es {
                    "Guionista y creativos"
                } else {
                    "Copy & creatives"
                }
                .into(),
                soul: if es {
                    "Creativo y directo; escribe hooks claros y probables."
                } else {
                    "Creative and direct; writes crisp, testable hooks."
                }
                .into(),
                instructions: String::new(),
                expression: "happy".into(),
                notifications: true,
                paused: false,
                pinned: true,
                ..BotConfig::default()
            }),
        },
        Agent {
            id: "bot-luma".into(),
            name: "Luma".into(),
            folder: "mango-harness".into(),
            provider: "google".into(),
            model: Some("gemini-3-pro".into()),
            effort: Some("high".into()),
            task: if es { "PM de producto" } else { "Product PM" }.into(),
            status: Status::Done,
            started_at: NOW_MS - 3 * 86_400_000,
            finished_at: Some(NOW_MS - 7_200_000),
            progress: None,
            output: String::new(),
            answer: String::new(),
            approved: false,
            parent: None,
            avatar: AgentAvatar {
                shape: "star".into(),
                color: "#a3e0df".into(),
            },
            inspector: None,
            profile_id: None,
            group: None,
            activity: None,
            plan: Vec::new(),
            archived: false,
            recovered: false,
            messages: Vec::new(),
            tool_calls: Vec::new(),
            bot: Some(BotConfig {
                role: if es { "PM de producto" } else { "Product PM" }.into(),
                soul: String::new(),
                instructions: String::new(),
                expression: "curious".into(),
                notifications: true,
                paused: false,
                pinned: false,
                ..BotConfig::default()
            }),
        },
        Agent {
            id: "bot-kira".into(),
            name: "Kira".into(),
            folder: "lyddia".into(),
            provider: "anthropic".into(),
            model: Some("claude-sonnet-4-5".into()),
            effort: Some("medium".into()),
            task: if es {
                "Contenido orgánico"
            } else {
                "Organic content"
            }
            .into(),
            status: Status::Done,
            started_at: NOW_MS - 9 * 86_400_000,
            finished_at: Some(NOW_MS - 86_400_000),
            progress: None,
            output: String::new(),
            answer: String::new(),
            approved: false,
            parent: None,
            avatar: AgentAvatar {
                shape: "heart".into(),
                color: "#f094d0".into(),
            },
            inspector: None,
            profile_id: None,
            group: None,
            activity: None,
            plan: Vec::new(),
            archived: false,
            recovered: false,
            messages: Vec::new(),
            tool_calls: Vec::new(),
            bot: Some(BotConfig {
                role: if es {
                    "Contenido orgánico"
                } else {
                    "Organic content"
                }
                .into(),
                soul: String::new(),
                instructions: String::new(),
                expression: "calm".into(),
                notifications: false,
                paused: true,
                pinned: false,
                ..BotConfig::default()
            }),
        },
    ]
}

fn demo_bot_groups(lang: Lang) -> Vec<Group> {
    let es = lang == Lang::Es;
    vec![
        Group {
            id: "bot-group-growth".into(),
            name: if es { "Crecimiento" } else { "Growth" }.into(),
            members: vec![
                "bot-sol".into(),
                "bot-vera".into(),
                "bot-mateo".into(),
            ],
            chief: Some("bot-sol".into()),
            rules: if es {
                "Cada quien responde solo si lo mencionan. Si no tiene nada que aportar, responde [NO_REPLY]. Respuestas cortas, en español y con datos verificados."
            } else {
                "Each bot replies only when mentioned. If it has nothing to add, it answers [NO_REPLY]. Short answers, in Spanish, with verified data."
            }
            .into(),
            project: Some("sonata".into()),
            is_bot_group: true,
            notifications: true,
            pinned: true,
            created_at: NOW_MS - 10 * 86_400_000,
            updated_at: NOW_MS - 180_000,
            messages: vec![
                GroupMessage {
                    id: "bg-rn-1".into(),
                    sender: GroupSender::Chief,
                    text: String::new(),
                    at: NOW_MS - 5_400_000,
                    attachments: Vec::new(),
                    error: None,
                    scheduled_run: Some(ScheduledRunNotice {
                        task_id: "task-grp-pulse".into(),
                        task_name: if es { "Pulso diario" } else { "Daily pulse" }.into(),
                        run_id: "run-grp-1".into(),
                        at: NOW_MS - 5_400_000,
                        status: RunStatus::Done,
                    }),
                },
                GroupMessage {
                    id: "bg-m1".into(),
                    sender: GroupSender::Agent {
                        id: "bot-sol".into(),
                        name: "Sol".into(),
                        folder: "sonata".into(),
                        avatar: AgentAvatar {
                            shape: "flower".into(),
                            color: "#b494f0".into(),
                        },
                    },
                    text: if es {
                        "Pulso de ayer: gasto $217.87, 4 registros, CPA $54.47. 0 pagos y 3 checkouts expirados. Hoy: 6 cuentas nuevas y 0 pedidos."
                    } else {
                        "Yesterday's pulse: spend $217.87, 4 signups, CPA $54.47. 0 payments and 3 expired checkouts. Today: 6 new accounts and 0 orders."
                    }
                    .into(),
                    at: NOW_MS - 5_340_000,
                    attachments: Vec::new(),
                    error: None,
                    scheduled_run: None,
                },
                GroupMessage {
                    id: "bg-m2".into(),
                    sender: GroupSender::Owner,
                    text: if es {
                        "@Vera ¿cómo viene el CPA del ad set de cumpleaños? @Mateo deja listos 3 hooks nuevos para mañana."
                    } else {
                        "@Vera how is the CPA on the birthday ad set? @Mateo get 3 new hooks ready for tomorrow."
                    }
                    .into(),
                    at: NOW_MS - 5_220_000,
                    attachments: Vec::new(),
                    error: None,
                    scheduled_run: None,
                },
                GroupMessage {
                    id: "bg-m3".into(),
                    sender: GroupSender::Agent {
                        id: "bot-vera".into(),
                        name: "Vera".into(),
                        folder: "sonata".into(),
                        avatar: AgentAvatar {
                            shape: "petal".into(),
                            color: "#d4ed95".into(),
                        },
                    },
                    text: if es {
                        "El CPA de cumpleaños viene en $47.18, 13% abajo del promedio. Mantendría el presupuesto igual hoy."
                    } else {
                        "Birthday CPA is $47.18, 13% below the average. I'd keep the budget as is today."
                    }
                    .into(),
                    at: NOW_MS - 5_160_000,
                    attachments: Vec::new(),
                    error: None,
                    scheduled_run: None,
                },
                GroupMessage {
                    id: "bg-m4".into(),
                    sender: GroupSender::Agent {
                        id: "bot-mateo".into(),
                        name: "Mateo".into(),
                        folder: "sonata".into(),
                        avatar: AgentAvatar {
                            shape: "cloud".into(),
                            color: "#f8c48d".into(),
                        },
                    },
                    text: if es {
                        "Listos los 3 hooks para mañana: «Este cumpleaños, regálale su propia canción» · «No es una tarjeta. Es su canción» · «Cuenta su historia y escúchala en 2 minutos»."
                    } else {
                        "3 hooks ready for tomorrow: \"This birthday, gift them their own song\" · \"Not a card. Their song.\" · \"Tell their story and hear it in 2 minutes.\""
                    }
                    .into(),
                    at: NOW_MS - 5_100_000,
                    attachments: Vec::new(),
                    error: None,
                    scheduled_run: None,
                },
            ],
        },
        Group {
            id: "bot-group-product".into(),
            name: if es { "Producto" } else { "Product" }.into(),
            members: vec!["bot-luma".into(), "bot-sol".into()],
            chief: Some("bot-luma".into()),
            rules: if es {
                "Prioriza backlog y métricas de activación. Responde [NO_REPLY] si no hay novedades."
            } else {
                "Prioritize backlog and activation metrics. Reply [NO_REPLY] if nothing changed."
            }
            .into(),
            project: Some("mango-harness".into()),
            is_bot_group: true,
            notifications: true,
            pinned: false,
            created_at: NOW_MS - 8 * 86_400_000,
            updated_at: NOW_MS - 14_400_000,
            messages: Vec::new(),
        },
    ]
}

fn demo_scheduled_tasks(lang: Lang) -> Vec<ScheduledTask> {
    let es = lang == Lang::Es;
    vec![
        ScheduledTask {
            id: "task-sol-morning".into(),
            name: if es { "Resumen matutino" } else { "Morning recap" }.into(),
            prompt: if es {
                "Revisa ayer en Meta Ads, Supabase y Stripe y resume gasto, registros, checkouts y pagos en 5 bullets."
            } else {
                "Review yesterday in Meta Ads, Supabase and Stripe and summarize spend, signups, checkouts and payments in 5 bullets."
            }
            .into(),
            target: TaskTarget::Bot {
                bot_id: "bot-sol".into(),
            },
            agent_profile: Some("builder".into()),
            schedule: TaskSchedule {
                preset: SchedulePreset::Weekdays,
                days: vec![0, 1, 2, 3, 4],
                hour: 9,
                minute: 0,
                interval_hours: None,
                window_start_hour: None,
                window_end_hour: None,
                timezone: "CDMX".into(),
            },
            enabled: true,
            notify: true,
            next_run_at: Some(NOW_MS + 22 * 3_600_000),
            last_run_at: Some(NOW_MS - 5_400_000),
            runs: vec![
                TaskRun {
                    id: "run-sol-1".into(),
                    started_at: NOW_MS - 5_400_000,
                    finished_at: Some(NOW_MS - 5_328_000),
                    duration_ms: Some(72_000),
                    status: RunStatus::Done,
                    excerpt: if es {
                        "Gasto $217.87, 4 registros, CPA $54.47. 0 pagos, 3 checkouts expirados. 6 cuentas nuevas hoy."
                    } else {
                        "Spend $217.87, 4 signups, CPA $54.47. 0 payments, 3 expired checkouts. 6 new accounts today."
                    }
                    .into(),
                    message_id: Some("sol-m1".into()),
                },
                TaskRun {
                    id: "run-sol-2".into(),
                    started_at: NOW_MS - 86_400_000 - 5_400_000,
                    finished_at: Some(NOW_MS - 86_400_000 - 5_336_000),
                    duration_ms: Some(64_000),
                    status: RunStatus::Done,
                    excerpt: if es {
                        "Gasto $188.20, 5 registros, CPA $37.64. 0 pagos. Frecuencia 1.6 en el ad set de cumpleaños."
                    } else {
                        "Spend $188.20, 5 signups, CPA $37.64. 0 payments. Frequency 1.6 on the birthday ad set."
                    }
                    .into(),
                    message_id: Some("sol-m1".into()),
                },
                TaskRun {
                    id: "run-sol-3".into(),
                    started_at: NOW_MS - 2 * 86_400_000 - 5_400_000,
                    finished_at: Some(NOW_MS - 2 * 86_400_000 - 5_319_000),
                    duration_ms: Some(81_000),
                    status: RunStatus::Done,
                    excerpt: if es {
                        "Gasto $210.40, 4 registros, CPA $52.60. 1 checkout iniciado (expirado)."
                    } else {
                        "Spend $210.40, 4 signups, CPA $52.60. 1 checkout started (expired)."
                    }
                    .into(),
                    message_id: Some("sol-m1".into()),
                },
                TaskRun {
                    id: "run-sol-4".into(),
                    started_at: NOW_MS - 3 * 86_400_000 - 5_400_000,
                    finished_at: Some(NOW_MS - 3 * 86_400_000 - 5_342_000),
                    duration_ms: Some(58_000),
                    status: RunStatus::Failed,
                    excerpt: if es {
                        "No se pudo leer Stripe (timeout). Reintentado automáticamente a las 9:05."
                    } else {
                        "Stripe read failed (timeout). Retried automatically at 9:05."
                    }
                    .into(),
                    message_id: None,
                },
                TaskRun {
                    id: "run-sol-5".into(),
                    started_at: NOW_MS - 4 * 86_400_000 - 5_400_000,
                    finished_at: Some(NOW_MS - 4 * 86_400_000 - 5_331_000),
                    duration_ms: Some(69_000),
                    status: RunStatus::Done,
                    excerpt: if es {
                        "Gasto $150.02, 3 registros, CPA $50.01. Sin checkouts."
                    } else {
                        "Spend $150.02, 3 signups, CPA $50.01. No checkouts."
                    }
                    .into(),
                    message_id: Some("sol-m1".into()),
                },
            ],
            created_at: NOW_MS - 10 * 86_400_000,
            updated_at: NOW_MS - 5_328_000,
        },
        ScheduledTask {
            id: "task-sol-cpa".into(),
            name: if es { "Alerta de CPA" } else { "CPA alert" }.into(),
            prompt: if es {
                "Compara el CPA de ayer contra el promedio de 7 días y avísame si sube más de 25%."
            } else {
                "Compare yesterday's CPA against the 7-day average and alert me if it rises more than 25%."
            }
            .into(),
            target: TaskTarget::Bot {
                bot_id: "bot-sol".into(),
            },
            agent_profile: Some("builder".into()),
            schedule: TaskSchedule {
                preset: SchedulePreset::Custom,
                days: vec![0, 1, 2, 3, 4, 5, 6],
                hour: 8,
                minute: 0,
                interval_hours: Some(4),
                window_start_hour: Some(8),
                window_end_hour: Some(20),
                timezone: "CDMX".into(),
            },
            enabled: true,
            notify: true,
            next_run_at: Some(NOW_MS + 4 * 3_600_000),
            last_run_at: Some(NOW_MS - 1_800_000),
            runs: vec![TaskRun {
                id: "run-cpa-1".into(),
                started_at: NOW_MS - 1_800_000,
                finished_at: Some(NOW_MS - 1_762_000),
                duration_ms: Some(38_000),
                status: RunStatus::Done,
                excerpt: if es {
                    "CPA $54.47 (-13% vs promedio 7 días)."
                } else {
                    "CPA $54.47 (-13% vs 7-day average)."
                }
                .into(),
                message_id: None,
            }],
            created_at: NOW_MS - 8 * 86_400_000,
            updated_at: NOW_MS - 1_762_000,
        },
        ScheduledTask {
            id: "task-sol-ads".into(),
            name: if es { "Resumen de ads" } else { "Ads recap" }.into(),
            prompt: if es {
                "Resume el rendimiento de pauta del día por ad set y señala fatiga creativa."
            } else {
                "Summarize today's ad performance by ad set and flag creative fatigue."
            }
            .into(),
            target: TaskTarget::Bot {
                bot_id: "bot-sol".into(),
            },
            agent_profile: Some("builder".into()),
            schedule: TaskSchedule {
                preset: SchedulePreset::Daily,
                days: vec![0, 1, 2, 3, 4, 5, 6],
                hour: 18,
                minute: 0,
                interval_hours: None,
                window_start_hour: None,
                window_end_hour: None,
                timezone: "CDMX".into(),
            },
            enabled: true,
            notify: true,
            next_run_at: Some(NOW_MS + 6 * 3_600_000),
            last_run_at: Some(NOW_MS - 18 * 3_600_000),
            runs: Vec::new(),
            created_at: NOW_MS - 7 * 86_400_000,
            updated_at: NOW_MS - 18 * 3_600_000,
        },
        ScheduledTask {
            id: "task-sol-comments".into(),
            name: if es {
                "Revisar comentarios de pauta"
            } else {
                "Review ad comments"
            }
            .into(),
            prompt: if es {
                "Lee los comentarios nuevos de los anuncios y resume quejas o preguntas frecuentes."
            } else {
                "Read new comments on active ads and summarize complaints or frequent questions."
            }
            .into(),
            target: TaskTarget::Bot {
                bot_id: "bot-sol".into(),
            },
            agent_profile: Some("builder".into()),
            schedule: TaskSchedule {
                preset: SchedulePreset::Weekly,
                days: vec![4],
                hour: 17,
                minute: 0,
                interval_hours: None,
                window_start_hour: None,
                window_end_hour: None,
                timezone: "CDMX".into(),
            },
            enabled: false,
            notify: false,
            next_run_at: None,
            last_run_at: Some(NOW_MS - 3 * 86_400_000),
            runs: Vec::new(),
            created_at: NOW_MS - 9 * 86_400_000,
            updated_at: NOW_MS - 2 * 86_400_000,
        },
        ScheduledTask {
            id: "task-vera-cpa".into(),
            name: if es {
                "Revisar CPA de ayer"
            } else {
                "Review yesterday's CPA"
            }
            .into(),
            prompt: if es {
                "Audita el CPA por conjunto de anuncios y sugiere ajustes de presupuesto."
            } else {
                "Audit CPA by ad set and suggest budget adjustments."
            }
            .into(),
            target: TaskTarget::Bot {
                bot_id: "bot-vera".into(),
            },
            agent_profile: None,
            schedule: TaskSchedule {
                preset: SchedulePreset::Daily,
                days: vec![0, 1, 2, 3, 4, 5, 6],
                hour: 12,
                minute: 0,
                interval_hours: None,
                window_start_hour: None,
                window_end_hour: None,
                timezone: "CDMX".into(),
            },
            enabled: true,
            notify: true,
            next_run_at: Some(NOW_MS + 4_320_000),
            last_run_at: Some(NOW_MS - 82_000_000),
            runs: Vec::new(),
            created_at: NOW_MS - 6 * 86_400_000,
            updated_at: NOW_MS - 82_000_000,
        },
        ScheduledTask {
            id: "task-mateo-hooks".into(),
            name: if es { "3 hooks nuevos" } else { "3 new hooks" }.into(),
            prompt: if es {
                "Propón 3 hooks nuevos para los anuncios de cumpleaños y compártelos con Vera."
            } else {
                "Propose 3 new hooks for birthday ads and share them with Vera."
            }
            .into(),
            target: TaskTarget::Bot {
                bot_id: "bot-mateo".into(),
            },
            agent_profile: None,
            schedule: TaskSchedule {
                preset: SchedulePreset::Weekly,
                days: vec![1],
                hour: 10,
                minute: 0,
                interval_hours: None,
                window_start_hour: None,
                window_end_hour: None,
                timezone: "CDMX".into(),
            },
            enabled: true,
            notify: true,
            next_run_at: Some(NOW_MS + 24 * 3_600_000),
            last_run_at: Some(NOW_MS - 5 * 86_400_000),
            runs: Vec::new(),
            created_at: NOW_MS - 5 * 86_400_000,
            updated_at: NOW_MS - 5 * 86_400_000,
        },
        ScheduledTask {
            id: "task-grp-pulse".into(),
            name: if es { "Pulso diario" } else { "Daily pulse" }.into(),
            prompt: if es {
                "Revisa ayer y publica un pulso de 3 bullets: gasto, registros, checkouts y pagos."
            } else {
                "Review yesterday and post a 3-bullet pulse: spend, signups, checkouts and payments."
            }
            .into(),
            target: TaskTarget::Group {
                group_id: "bot-group-growth".into(),
                assignees: vec!["bot-sol".into()],
            },
            agent_profile: None,
            schedule: TaskSchedule {
                preset: SchedulePreset::Weekdays,
                days: vec![0, 1, 2, 3, 4],
                hour: 9,
                minute: 0,
                interval_hours: None,
                window_start_hour: None,
                window_end_hour: None,
                timezone: "CDMX".into(),
            },
            enabled: true,
            notify: true,
            next_run_at: Some(NOW_MS + 23 * 3_600_000),
            last_run_at: Some(NOW_MS - 5_400_000),
            runs: vec![TaskRun {
                id: "run-grp-1".into(),
                started_at: NOW_MS - 5_400_000,
                finished_at: Some(NOW_MS - 5_359_000),
                duration_ms: Some(41_000),
                status: RunStatus::Done,
                excerpt: if es {
                    "Gasto $217.87, 4 registros, CPA $54.47."
                } else {
                    "Spend $217.87, 4 signups, CPA $54.47."
                }
                .into(),
                message_id: Some("bg-m1".into()),
            }],
            created_at: NOW_MS - 9 * 86_400_000,
            updated_at: NOW_MS - 5_359_000,
        },
        ScheduledTask {
            id: "task-grp-weekly".into(),
            name: if es { "Reporte semanal" } else { "Weekly report" }.into(),
            prompt: if es {
                "Cada bot aporta su área (ads, creativos, producto) y Sol cierra el reporte semanal."
            } else {
                "Each bot contributes its area (ads, creatives, product) and Sol closes the weekly report."
            }
            .into(),
            target: TaskTarget::Group {
                group_id: "bot-group-growth".into(),
                assignees: vec![],
            },
            agent_profile: None,
            schedule: TaskSchedule {
                preset: SchedulePreset::Weekly,
                days: vec![0],
                hour: 8,
                minute: 0,
                interval_hours: None,
                window_start_hour: None,
                window_end_hour: None,
                timezone: "CDMX".into(),
            },
            enabled: true,
            notify: true,
            next_run_at: Some(NOW_MS + 46 * 3_600_000),
            last_run_at: Some(NOW_MS - 5 * 86_400_000),
            runs: vec![TaskRun {
                id: "run-grp-weekly-1".into(),
                started_at: NOW_MS - 5 * 86_400_000,
                finished_at: Some(NOW_MS - 5 * 86_400_000 + 190_000),
                duration_ms: Some(190_000),
                status: RunStatus::Done,
                excerpt: if es {
                    "Reporte semanal consolidado por Sol, Vera y Mateo."
                } else {
                    "Weekly report consolidated by Sol, Vera and Mateo."
                }
                .into(),
                message_id: None,
            }],
            created_at: NOW_MS - 12 * 86_400_000,
            updated_at: NOW_MS - 5 * 86_400_000,
        },
        ScheduledTask {
            id: "task-grp-hooks".into(),
            name: if es {
                "Revisión de hooks"
            } else {
                "Hook review"
            }
            .into(),
            prompt: if es {
                "Mateo propone 3 hooks nuevos y Vera los prioriza por CTR histórico."
            } else {
                "Mateo proposes 3 new hooks and Vera ranks them by historical CTR."
            }
            .into(),
            target: TaskTarget::Group {
                group_id: "bot-group-growth".into(),
                assignees: vec!["bot-mateo".into(), "bot-vera".into()],
            },
            agent_profile: None,
            schedule: TaskSchedule {
                preset: SchedulePreset::Weekly,
                days: vec![2],
                hour: 16,
                minute: 0,
                interval_hours: None,
                window_start_hour: None,
                window_end_hour: None,
                timezone: "CDMX".into(),
            },
            enabled: false,
            notify: false,
            next_run_at: None,
            last_run_at: Some(NOW_MS - 3 * 86_400_000),
            runs: Vec::new(),
            created_at: NOW_MS - 11 * 86_400_000,
            updated_at: NOW_MS - 3 * 86_400_000,
        },
        ScheduledTask {
            id: "task-grp-product".into(),
            name: if es {
                "Revisión de backlog"
            } else {
                "Backlog review"
            }
            .into(),
            prompt: if es {
                "Revisa el backlog y resume prioridades para el siguiente sprint."
            } else {
                "Review the backlog and summarize priorities for the next sprint."
            }
            .into(),
            target: TaskTarget::Group {
                group_id: "bot-group-product".into(),
                assignees: vec![],
            },
            agent_profile: None,
            schedule: TaskSchedule {
                preset: SchedulePreset::Weekly,
                days: vec![4],
                hour: 17,
                minute: 0,
                interval_hours: None,
                window_start_hour: None,
                window_end_hour: None,
                timezone: "CDMX".into(),
            },
            enabled: true,
            notify: true,
            next_run_at: Some(NOW_MS + 96 * 3_600_000),
            last_run_at: Some(NOW_MS - 6 * 86_400_000),
            runs: Vec::new(),
            created_at: NOW_MS - 8 * 86_400_000,
            updated_at: NOW_MS - 6 * 86_400_000,
        },
    ]
}
