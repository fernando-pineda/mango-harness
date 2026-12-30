import { useEffect, useMemo, useRef, useState } from "react"
import { MangoFoldAvatar, type FoldEyesId, type FoldShapeId } from "@/components/avatars"
import { useLang } from "@/i18n/lang"
import { ensureGsap, gsap, useInView, usePrefersReducedMotion } from "@/lib/motion"

type LocalizedPair = readonly [en: string, es: string]

interface HighlightCardMeta {
  readonly id: string
  readonly panelBg: string
  readonly title: LocalizedPair
  readonly lead: LocalizedPair
  readonly points: readonly LocalizedPair[]
}

const HIGHLIGHT_CARDS: readonly HighlightCardMeta[] = [
  {
    id: "providers",
    panelBg: "#9ec3d5",
    title: ["Live provider quota in view", "Cuota de proveedores a la vista"],
    lead: [
      "Track Claude Code, Codex, Antigravity, OpenCode, and ZCode windows from one calm gauge.",
      "Sigue Claude Code, Codex, Antigravity, OpenCode y ZCode desde un solo medidor claro.",
    ],
    points: [
      ["Per-provider rolling windows", "Ventanas móviles por proveedor"],
      ["Automatic reset countdowns", "Cuenta regresiva de reinicio"],
      ["Zero patched CLIs or hooks", "Sin parchar CLIs ni hooks"],
      ["Synced to desktop and iPhone", "Sincronizado en escritorio y iPhone"],
    ],
  },
  {
    id: "dispatch",
    panelBg: "#c4f041",
    title: ["Parallel agents, zero collisions", "Agentes en paralelo, cero choques"],
    lead: [
      "Chief splits work into isolated git worktrees so multiple agents build, review, and merge at once.",
      "Chief reparte tareas en worktrees de git aislados para construir, revisar y fusionar a la vez.",
    ],
    points: [
      ["One worktree per task", "Un worktree por tarea"],
      ["Live step and tool activity", "Pasos y herramientas en vivo"],
      ["Diff preview before merge", "Vista de cambios antes de fusionar"],
      ["Task-derived Fold avatars", "Avatares Fold por tarea"],
    ],
  },
  {
    id: "schedules",
    panelBg: "#fa8e66",
    title: ["Recurring bots on autopilot", "Bots recurrentes en piloto automático"],
    lead: [
      "Schedule daily recaps, triage sweeps, and weekly digests that land right inside each bot chat.",
      "Programa resúmenes diarios, triajes y reportes semanales directo en el chat de cada bot.",
    ],
    points: [
      ["Interval, daily, weekly, monthly", "Intervalo, diario, semanal, mensual"],
      ["Next-run badges in sidebar", "Próxima ejecución en la barra lateral"],
      ["Quiet hours & instant pause", "Pausa instantánea y control total"],
      ["Shared timeline across devices", "Línea de tiempo sincronizada"],
    ],
  },
  {
    id: "watchers",
    panelBg: "#aac2aa",
    title: ["Quiet signal from every alert", "Señal limpia ante cada alerta"],
    lead: [
      "Watchers debounce Sentry, Slack, GitHub CI, and webhook events before waking Chief.",
      "Los watchers filtran eventos de Sentry, Slack, GitHub CI y webhooks antes de despertar a Chief.",
    ],
    points: [
      ["Debounced event triage", "Triaje con debounce por evento"],
      ["Noise filtered automatically", "Ruido filtrado automáticamente"],
      ["Escalations routed by #project", "Escalaciones por #proyecto"],
      ["Draft replies, never auto-send", "Solo borradores, nunca envío automático"],
    ],
  },
  {
    id: "chief-mcp",
    panelBg: "#f3bd77",
    title: ["Chief wired to MCPJungle", "Chief conectado a MCPJungle"],
    lead: [
      "One loopback gateway shares GitHub, Linear, Slack, and Postgres tools across every agent.",
      "Un gateway local comparte GitHub, Linear, Slack y Postgres con cada agente.",
    ],
    points: [
      ["Single local MCP endpoint", "Un único endpoint MCP local"],
      ["Owner-controlled tool toggles", "Controles por herramienta del dueño"],
      ["Read-only learning reviews", "Revisiones de aprendizaje solo lectura"],
      ["Distilled Memories & Wiki", "Memorias destiladas y Wiki"],
    ],
  },
  {
    id: "groups",
    panelBg: "#bce6fa",
    title: ["Bot groups that ship together", "Grupos de bots que entregan juntos"],
    lead: [
      "Pair persistent bots under a supervisor with @mentions, shared memory, and live progress.",
      "Coordina bots persistentes bajo un supervisor con @menciones, memoria compartida y avance en vivo.",
    ],
    points: [
      ["Supervisor-led coordination", "Coordinación con supervisor"],
      ["Targeted @mention handoffs", "Relevos claros con @menciones"],
      ["Synchronized task checklists", "Listas de tareas sincronizadas"],
      ["Instant iPhone notifications", "Notificaciones en iPhone"],
    ],
  },
] as const

/* ----------------------------------------------------------------------------
   Widget 1/6: Live Provider Usage Gauge
   ---------------------------------------------------------------------------- */

interface UsageSnapshot {
  readonly claude: number
  readonly codex: number
  readonly antigravity: number
  readonly opencode: number
  readonly eyes: FoldEyesId
  readonly windowLabel: LocalizedPair
}

const DEFAULT_USAGE: UsageSnapshot = {
  claude: 28,
  codex: 20,
  antigravity: 15,
  opencode: 8,
  eyes: "calm",
  windowLabel: ["5h rolling window", "Ventana móvil 5h"],
}

const USAGE_SNAPSHOTS: readonly UsageSnapshot[] = [
  DEFAULT_USAGE,
  { claude: 34, codex: 16, antigravity: 18, opencode: 11, eyes: "focused", windowLabel: ["Peak build sprint", "Sprint de compilación"] },
  { claude: 19, codex: 26, antigravity: 10, opencode: 7, eyes: "happy", windowLabel: ["Light review cycle", "Ciclo de revisión"] },
  { claude: 25, codex: 18, antigravity: 22, opencode: 10, eyes: "curious", windowLabel: ["Multi-agent swarm", "Enjambre multiagente"] },
] as const

const GAUGE_ARC = "M 34 198 A 176 176 0 0 1 386 198"

function ProviderGaugeWidget({ active, reduced }: { readonly active: boolean; readonly reduced: boolean }) {
  const { lang, t } = useLang()
  const [stepIndex, setStepIndex] = useState(0)
  const snapshot = USAGE_SNAPSHOTS[stepIndex] ?? DEFAULT_USAGE

  const needleRef = useRef<SVGLineElement>(null)
  const readoutRef = useRef<HTMLSpanElement>(null)
  const segRefs = useRef<(SVGPathElement | null)[]>([])
  const valuesRef = useRef({
    claude: snapshot.claude,
    codex: snapshot.codex,
    antigravity: snapshot.antigravity,
    opencode: snapshot.opencode,
  })

  useEffect(() => {
    const applyValues = () => {
      const v = valuesRef.current
      const total = Math.min(98, v.claude + v.codex + v.antigravity + v.opencode)
      const deg = -180 * (1 - total / 100)
      if (needleRef.current) {
        needleRef.current.style.transform = `rotate(${String(deg)}deg)`
      }
      if (readoutRef.current) {
        readoutRef.current.textContent = `${String(Math.round(total))}%`
      }
      const list = [v.claude, v.codex, v.antigravity, v.opencode]
      let offset = 0
      for (let i = 0; i < 4; i++) {
        const el = segRefs.current[i]
        const val = list[i] ?? 0
        if (el) {
          el.setAttribute("stroke-dasharray", `${String(val)} 100`)
          el.setAttribute("stroke-dashoffset", String(-offset))
        }
        offset += val
      }
    }

    applyValues()
    if (!active || reduced) return

    ensureGsap()
    const target = USAGE_SNAPSHOTS[stepIndex] ?? DEFAULT_USAGE
    const tween = gsap.to(valuesRef.current, {
      claude: target.claude,
      codex: target.codex,
      antigravity: target.antigravity,
      opencode: target.opencode,
      duration: 1.35,
      ease: "power2.inOut",
      onUpdate: applyValues,
    })

    return () => {
      tween.kill()
    }
  }, [active, reduced, stepIndex])

  useEffect(() => {
    if (!active || reduced) return
    const timer = window.setInterval(() => {
      setStepIndex((prev) => (prev + 1) % USAGE_SNAPSHOTS.length)
    }, 3200)
    return () => {
      window.clearInterval(timer)
    }
  }, [active, reduced])

  const totalUsed = snapshot.claude + snapshot.codex + snapshot.antigravity + snapshot.opencode
  const headroom = Math.max(0, 100 - totalUsed)

  const legend = [
    { label: "Claude Code", pct: snapshot.claude, color: "#c4f041" },
    { label: "Codex", pct: snapshot.codex, color: "#9ec3d5" },
    { label: "Antigravity", pct: snapshot.antigravity, color: "#bce6fa" },
    { label: "OpenCode", pct: snapshot.opencode, color: "#d2d2d2" },
    { label: t("Free", "Libre"), pct: headroom, color: "#f0f0f0" },
  ] as const

  return (
    <div className="relative flex h-full w-full flex-col justify-between p-5 sm:p-6">
      <div className="flex items-start justify-between gap-3">
        <div>
          <p className="text-[clamp(18px,calc(24*var(--spacing)),26px)] font-semibold leading-[1.08] tracking-[-0.025em] text-black/50">
            {t("Provider usage", "Uso de proveedores")}
          </p>
          <p className="mt-1 font-mono text-[11px] uppercase tracking-[0.06em] text-black/45">
            {lang === "es" ? snapshot.windowLabel[1] : snapshot.windowLabel[0]}
          </p>
        </div>
        <div className="flex items-center gap-2 rounded-full bg-white py-1 pl-1 pr-3 shadow-[0_2px_10px_rgba(0,0,0,0.04)]">
          <MangoFoldAvatar
            shape="pocket"
            color="#f8c48d"
            eyes={snapshot.eyes}
            hoverEyes="excited"
            size={36}
            seed="hl-chief-gauge"
            animated={active && !reduced}
          />
          <span className="text-[12px] font-medium tracking-[-0.01em] text-[#1c1c1a]">Chief</span>
        </div>
      </div>

      <div className="relative mx-auto my-2 w-full max-w-[420px]">
        <svg viewBox="0 0 420 218" className="block w-full overflow-visible" aria-hidden="true">
          <path d={GAUGE_ARC} fill="none" stroke="#e2e2e2" strokeWidth="44" pathLength={100} />
          <path
            ref={(el) => {
              segRefs.current[0] = el
            }}
            d={GAUGE_ARC}
            fill="none"
            stroke="#c4f041"
            strokeWidth="44"
            pathLength={100}
            strokeDasharray={`${String(snapshot.claude)} 100`}
            strokeDashoffset="0"
          />
          <path
            ref={(el) => {
              segRefs.current[1] = el
            }}
            d={GAUGE_ARC}
            fill="none"
            stroke="#9ec3d5"
            strokeWidth="44"
            pathLength={100}
            strokeDasharray={`${String(snapshot.codex)} 100`}
            strokeDashoffset={String(-snapshot.claude)}
          />
          <path
            ref={(el) => {
              segRefs.current[2] = el
            }}
            d={GAUGE_ARC}
            fill="none"
            stroke="#bce6fa"
            strokeWidth="44"
            pathLength={100}
            strokeDasharray={`${String(snapshot.antigravity)} 100`}
            strokeDashoffset={String(-(snapshot.claude + snapshot.codex))}
          />
          <path
            ref={(el) => {
              segRefs.current[3] = el
            }}
            d={GAUGE_ARC}
            fill="none"
            stroke="#d2d2d2"
            strokeWidth="44"
            pathLength={100}
            strokeDasharray={`${String(snapshot.opencode)} 100`}
            strokeDashoffset={String(-(snapshot.claude + snapshot.codex + snapshot.antigravity))}
          />
          <line
            ref={needleRef}
            x1="210"
            y1="198"
            x2="404"
            y2="198"
            stroke="#1c1c1a"
            strokeWidth="2"
            strokeDasharray="4 4"
            strokeOpacity="0.45"
            style={{
              transformOrigin: "210px 198px",
              transform: `rotate(${String(-180 * (1 - totalUsed / 100))}deg)`,
            }}
          />
          <circle cx="210" cy="198" r="5" fill="#1c1c1a" />
        </svg>

        <div className="pointer-events-none absolute inset-x-0 bottom-[16%] flex flex-col items-center">
          <span
            ref={readoutRef}
            className="text-[clamp(30px,calc(44*var(--spacing)),46px)] font-bold leading-none tracking-[-0.03em] text-[#1c1c1a] tabular-nums"
          >
            {String(totalUsed)}%
          </span>
          <span className="mt-1.5 rounded-[6px] bg-[#e4e4e4] px-2 py-0.5 text-[10px] font-medium text-[#56564f]">
            {t("used across 4 providers", "en uso entre 4 proveedores")}
          </span>
        </div>
      </div>

      <div className="flex flex-wrap items-center justify-between gap-x-3 gap-y-2 rounded-[12px] bg-white px-3.5 py-2.5">
        {legend.map((item) => (
          <div key={item.label} className="flex items-center gap-1.5 text-[11px] font-medium text-[#1c1c1a]">
            <span
              className="h-2.5 w-2.5 shrink-0 rounded-[3px] border border-black/10"
              style={{ backgroundColor: item.color }}
            />
            <span className="text-[#6b6b66]">{item.label}</span>
            <span className="font-mono text-[10px] tabular-nums text-[#1c1c1a]">{String(item.pct)}%</span>
          </div>
        ))}
      </div>
    </div>
  )
}

/* ----------------------------------------------------------------------------
   Widget 2/6: Multi-Agent Dispatch Kanban
   ---------------------------------------------------------------------------- */

const KANBAN_COLS = [
  { id: "queued", color: "#9ec3d5", label: ["Queued", "En cola"] as LocalizedPair },
  { id: "running", color: "#fa8e66", label: ["Running", "En curso"] as LocalizedPair },
  { id: "review", color: "#c4f041", label: ["Review", "Revisión"] as LocalizedPair },
  { id: "merged", color: "#aac2aa", label: ["Merged", "Fusionado"] as LocalizedPair },
] as const

function DispatchKanbanWidget({ active, reduced }: { readonly active: boolean; readonly reduced: boolean }) {
  const { lang, t } = useLang()
  const [stage, setStage] = useState(0)
  const boardRef = useRef<HTMLDivElement>(null)
  const cardRef = useRef<HTMLDivElement>(null)
  const cursorRef = useRef<HTMLDivElement>(null)

  useEffect(() => {
    if (!active || reduced) return
    ensureGsap()
    const card = cardRef.current
    const cursor = cursorRef.current
    const board = boardRef.current
    if (!card || !cursor || !board) return

    const ctx = gsap.context(() => {
      const colStep = () => {
        const w = board.clientWidth
        return Math.max(60, (w - 18) / 4)
      }

      const tl = gsap.timeline({ repeat: -1, repeatDelay: 0.9 })
      tl.call(() => {
        setStage(0)
      })
        .set(card, { x: 0, y: 0, rotate: 0, scale: 1, opacity: 1 })
        .set(cursor, { x: 26, y: 38, opacity: 1 })
        // Lift & move Queued -> Running
        .to(card, { scale: 1.05, rotate: -2, duration: 0.25, ease: "power2.out" }, 0.35)
        .to(card, { x: () => colStep(), y: -12, duration: 0.95, ease: "power2.inOut" }, 0.6)
        .to(cursor, { x: () => colStep() + 26, y: 26, duration: 0.95, ease: "power2.inOut" }, 0.6)
        .to(card, { scale: 1, rotate: 0, y: 0, duration: 0.25, ease: "power2.out" }, 1.55)
        .to(cursor, { y: 38, duration: 0.25, ease: "power2.out" }, 1.55)
        .call(() => {
          setStage(1)
        })
        // Move Running -> Review
        .to(card, { scale: 1.05, rotate: 1.5, duration: 0.25, ease: "power2.out" }, 2.15)
        .to(card, { x: () => colStep() * 2, y: -14, duration: 0.95, ease: "power2.inOut" }, 2.4)
        .to(cursor, { x: () => colStep() * 2 + 26, y: 24, duration: 0.95, ease: "power2.inOut" }, 2.4)
        .to(card, { scale: 1, rotate: 0, y: 0, duration: 0.25, ease: "power2.out" }, 3.35)
        .to(cursor, { y: 38, duration: 0.25, ease: "power2.out" }, 3.35)
        .call(() => {
          setStage(2)
        })
        // Move Review -> Merged
        .to(card, { scale: 1.06, rotate: -1.8, duration: 0.25, ease: "power2.out" }, 3.95)
        .to(card, { x: () => colStep() * 3, y: -10, duration: 0.95, ease: "power2.inOut" }, 4.2)
        .to(cursor, { x: () => colStep() * 3 + 26, y: 28, duration: 0.95, ease: "power2.inOut" }, 4.2)
        .to(card, { scale: 1, rotate: 0, y: 0, duration: 0.28, ease: "back.out(2)" }, 5.15)
        .to(cursor, { y: 40, duration: 0.28, ease: "power2.out" }, 5.15)
        .call(() => {
          setStage(3)
        })
        .to({}, { duration: 1.3 })
        .to(card, { opacity: 0, scale: 0.92, duration: 0.28, ease: "power2.in" })
        .to(cursor, { x: 26, y: 38, duration: 0.45, ease: "power2.inOut" }, "<")
    }, boardRef)

    return () => {
      ctx.revert()
    }
  }, [active, reduced])

  const statusPill = useMemo(() => {
    if (stage >= 3) return { bg: "rgba(170,194,170,0.65)", text: t("Merged", "Fusionado") }
    if (stage === 2) return { bg: "rgba(196,240,65,0.65)", text: t("In review", "En revisión") }
    if (stage === 1) return { bg: "rgba(250,142,102,0.45)", text: t("Running", "En curso") }
    return { bg: "rgba(158,195,213,0.5)", text: t("Worktree", "Worktree") }
  }, [stage, t])

  return (
    <div className="relative flex h-full w-full flex-col justify-between p-5 sm:p-6">
      <div className="flex items-center justify-between gap-2">
        <p className="text-[clamp(18px,calc(24*var(--spacing)),26px)] font-semibold leading-[1.08] tracking-[-0.025em] text-black/50">
          {t("Dispatch board", "Tablero de despacho")}
        </p>
        <div className="flex items-center -space-x-1.5">
          <div className="rounded-full bg-white p-0.5 shadow-sm">
            <MangoFoldAvatar shape="escudo" color="#a2e2bc" eyes="focused" hoverEyes="curious" size={28} seed="hl-nori" animated={active && !reduced} />
          </div>
          <div className="rounded-full bg-white p-0.5 shadow-sm">
            <MangoFoldAvatar shape="petal" color="#91dcf2" eyes="thinking" hoverEyes="curious" size={28} seed="hl-milo" animated={active && !reduced} />
          </div>
          <div className="rounded-full bg-white p-0.5 shadow-sm">
            <MangoFoldAvatar shape="flower" color="#f094d0" eyes="happy" hoverEyes="excited" size={28} seed="hl-sora" animated={active && !reduced} />
          </div>
        </div>
      </div>

      <div ref={boardRef} className="relative mt-4 grid flex-1 grid-cols-4 gap-1.5">
        {KANBAN_COLS.map((col, idx) => (
          <div
            key={col.id}
            className="flex flex-col gap-2 rounded-[12px] border border-black/[0.08] bg-black/[0.025] p-1.5"
          >
            <div
              className="truncate rounded-[7px] px-1.5 py-1 text-center text-[10px] font-semibold tracking-[-0.01em] text-[#1c1c1a]"
              style={{ backgroundColor: col.color }}
            >
              {lang === "es" ? col.label[1] : col.label[0]}
            </div>

            <div className="rounded-[9px] bg-white p-2 shadow-[0_1px_2px_rgba(0,0,0,0.04)]">
              <div className="h-1.5 w-3/4 rounded-full bg-[#d9d9d9]" />
              <div className="mt-2.5 flex items-center justify-between">
                <span className="font-mono text-[8.5px] text-[#6b6b66]">
                  {idx === 0 ? "Nori" : idx === 1 ? "Milo" : idx === 2 ? "Sora" : "Kira"}
                </span>
                <span className="h-1.5 w-1.5 rounded-full" style={{ backgroundColor: col.color }} />
              </div>
            </div>

            {idx === 1 || idx === 3 ? (
              <div className="rounded-[9px] bg-white/85 p-2">
                <div className="h-1.5 w-2/3 rounded-full bg-[#e2e2e2]" />
                <div className="mt-2 h-2 w-10 rounded-full bg-black/[0.06]" />
              </div>
            ) : null}
          </div>
        ))}

        {/* Floating animated worktree card */}
        <div
          ref={cardRef}
          className="pointer-events-none absolute bottom-5 left-1.5 z-10 w-[calc(25%-9px)] min-w-[78px] rounded-[10px] border border-[#fa8e66] bg-white p-2 shadow-[0_10px_24px_rgba(0,0,0,0.09)] will-change-transform"
        >
          <p className="truncate font-mono text-[9px] font-medium text-[#1c1c1a]">#mango-harness</p>
          <p className="mt-0.5 truncate text-[8.5px] text-[#6b6b66]">wt/font-zoom</p>
          <span
            className="mt-2 inline-block rounded-[5px] px-1.5 py-0.5 text-[8.5px] font-semibold text-[#1c1c1a]"
            style={{ backgroundColor: statusPill.bg }}
          >
            {statusPill.text}
          </span>
        </div>

        {/* Animated Chief cursor pill */}
        <div
          ref={cursorRef}
          className="pointer-events-none absolute bottom-3 left-2 z-20 flex items-start gap-0.5 will-change-transform"
        >
          <svg width="12" height="13" viewBox="0 0 13 14" fill="none" aria-hidden="true">
            <path d="M1.5 1.5L11.5 6.4L6.8 7.6L4.9 12.2L1.5 1.5Z" fill="#000" stroke="#fff" strokeWidth="1" />
          </svg>
          <span className="mt-2 rounded-full rounded-tl-[2px] bg-black px-2 py-0.5 text-[9px] font-medium text-white shadow-sm">
            Chief
          </span>
        </div>
      </div>

      <div className="mt-3 flex items-center justify-between text-[11px] text-[#56564f]">
        <span className="font-mono text-[10px] uppercase tracking-[0.06em]">
          {t("Isolated git worktrees", "Worktrees de git aislados")}
        </span>
        <span className="font-medium text-[#1c1c1a]">Nori · Milo · Sora</span>
      </div>
    </div>
  )
}

/* ----------------------------------------------------------------------------
   Widget 3/6: Recurring Bot Tasks Timeline
   ---------------------------------------------------------------------------- */

interface ScheduleBar {
  readonly id: string
  readonly title: LocalizedPair
  readonly bot: string
  readonly shape: FoldShapeId
  readonly color: string
  readonly barBg: string
  readonly leftPct: number
  readonly widthPct: number
  readonly finishAt: number
}

const SCHEDULE_BARS: readonly ScheduleBar[] = [
  {
    id: "recap",
    title: ["09:00 Recap", "09:00 Resumen"],
    bot: "Sol",
    shape: "slender",
    color: "#b494f0",
    barBg: "#c4f041",
    leftPct: 2,
    widthPct: 48,
    finishAt: 0.34,
  },
  {
    id: "triage",
    title: ["14:00 Triage", "14:00 Triaje"],
    bot: "Vera",
    shape: "cloud",
    color: "#a3e0df",
    barBg: "#9ec3d5",
    leftPct: 26,
    widthPct: 50,
    finishAt: 0.63,
  },
  {
    id: "digest",
    title: ["Fri Digest", "Resumen Vie"],
    bot: "Mateo",
    shape: "star",
    color: "#8fb3f5",
    barBg: "#aac2aa",
    leftPct: 42,
    widthPct: 54,
    finishAt: 0.88,
  },
] as const

const TIME_TICKS = ["08:00", "12:00", "16:00", "Fri"] as const

function RecurringTimelineWidget({ active, reduced }: { readonly active: boolean; readonly reduced: boolean }) {
  const { lang, t } = useLang()
  const markerRef = useRef<HTMLDivElement>(null)
  const [doneCount, setDoneCount] = useState(reduced ? 2 : 0)

  useEffect(() => {
    const marker = markerRef.current
    if (!marker) return
    if (!active || reduced) {
      marker.style.left = "66%"
      return
    }

    ensureGsap()
    const progress = { p: 0 }
    const ctx = gsap.context(() => {
      const tl = gsap.timeline({ repeat: -1, repeatDelay: 0.8 })
      tl.to(progress, {
        p: 1,
        duration: 5.2,
        ease: "none",
        onUpdate: () => {
          const pct = 6 + progress.p * 88
          marker.style.left = `${String(pct)}%`
          const nextDone = SCHEDULE_BARS.filter((bar) => progress.p >= bar.finishAt).length
          setDoneCount((prev) => (prev === nextDone ? prev : nextDone))
        },
      }).to(progress, {
        p: 0,
        duration: 0.45,
        ease: "power2.inOut",
        onUpdate: () => {
          marker.style.left = `${String(6 + progress.p * 88)}%`
        },
        onComplete: () => {
          setDoneCount(0)
        },
      })
    }, markerRef)

    return () => {
      ctx.revert()
    }
  }, [active, reduced])

  return (
    <div className="relative flex h-full w-full flex-col justify-between p-5 sm:p-6">
      <div className="flex items-start justify-between gap-2">
        <p className="text-[clamp(18px,calc(24*var(--spacing)),26px)] font-semibold leading-[1.08] tracking-[-0.025em] text-black/50">
          {t("Recurring schedules", "Horarios recurrentes")}
        </p>
        <div className="text-right">
          <p className="font-mono text-[10px] uppercase tracking-[0.06em] text-[#6b6b66]">
            {t("Completed", "Completadas")}
          </p>
          <p className="text-[15px] font-semibold tabular-nums text-[#1c1c1a]">
            {String(doneCount)}/{String(SCHEDULE_BARS.length)}
          </p>
        </div>
      </div>

      <div className="relative mt-4 flex-1 overflow-hidden rounded-[14px] bg-white/60 px-3 py-5">
        {/* Vertical dashed grid lines */}
        <div className="pointer-events-none absolute inset-x-3 inset-y-3 grid grid-cols-4">
          {TIME_TICKS.map((tick) => (
            <div key={tick} className="border-l border-dashed border-black/15 first:border-l-0" />
          ))}
        </div>

        {/* Live sliding time marker */}
        <div
          ref={markerRef}
          className="pointer-events-none absolute bottom-3 top-2 z-20 w-[2px] -translate-x-1/2 bg-black will-change-transform"
          style={{ left: "66%" }}
        >
          <span className="absolute -left-[3px] top-0 h-2 w-2 bg-black" />
        </div>

        {/* 3 horizontal bot schedule pills */}
        <div className="relative z-10 flex h-full flex-col justify-center gap-4">
          {SCHEDULE_BARS.map((bar, idx) => {
            const isDone = doneCount > idx
            return (
              <div key={bar.id} className="relative h-12 w-full">
                <div
                  className="absolute top-0 flex h-12 items-center justify-between gap-2 rounded-full pl-2 pr-3 shadow-[0_2px_10px_rgba(0,0,0,0.05)] transition-opacity duration-300"
                  style={{
                    left: `${String(bar.leftPct)}%`,
                    width: `${String(bar.widthPct)}%`,
                    backgroundColor: bar.barBg,
                    opacity: isDone ? 0.72 : 1,
                  }}
                >
                  <div className="flex min-w-0 items-center gap-2">
                    <div className="shrink-0 rounded-full bg-white p-0.5">
                      <MangoFoldAvatar
                        shape={bar.shape}
                        color={bar.color}
                        eyes={isDone ? "happy" : "focused"}
                        hoverEyes="excited"
                        size={28}
                        seed={`hl-sched-${bar.id}`}
                        animated={active && !reduced}
                      />
                    </div>
                    <div className="min-w-0">
                      <p className="truncate text-[11px] font-semibold leading-tight text-[#1c1c1a]">
                        {lang === "es" ? bar.title[1] : bar.title[0]}
                      </p>
                      <p className="truncate font-mono text-[9px] text-black/60">@{bar.bot}</p>
                    </div>
                  </div>
                  <span
                    className="flex h-5 w-5 shrink-0 items-center justify-center rounded-full bg-black/15 text-black transition-transform duration-300"
                    style={{
                      transform: isDone ? "scale(1)" : "scale(0)",
                      opacity: isDone ? 1 : 0,
                    }}
                    aria-hidden="true"
                  >
                    <svg width="11" height="11" viewBox="0 0 12 12" fill="none">
                      <path d="M2.5 6.2L5 8.7L9.5 3.6" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" />
                    </svg>
                  </span>
                </div>
              </div>
            )
          })}
        </div>
      </div>

      <div className="mt-3 grid grid-cols-4 text-center font-mono text-[10px] text-[#6b6b66]">
        {TIME_TICKS.map((tick) => (
          <span key={tick}>{tick === "Fri" ? t("Fri", "Vie") : tick}</span>
        ))}
      </div>
    </div>
  )
}

/* ----------------------------------------------------------------------------
   Widget 4/6: Event-Driven Watchers Feed
   ---------------------------------------------------------------------------- */

interface WatcherEvent {
  readonly id: string
  readonly source: string
  readonly bg: string
  readonly summary: LocalizedPair
  readonly meta: string
  readonly escalate: boolean
}

const DEFAULT_WATCHER_EVENT: WatcherEvent = {
  id: "sentry-p0",
  source: "Sentry P0",
  bg: "#fa8e66",
  summary: ["Checkout timeout spike (42 users)", "Pico de timeout en checkout (42 usuarios)"],
  meta: "prod · 12s ago",
  escalate: true,
}

const WATCHER_EVENTS: readonly WatcherEvent[] = [
  DEFAULT_WATCHER_EVENT,
  {
    id: "slack-ops",
    source: "Slack #ops",
    bg: "#bce6fa",
    summary: ["Routine nightly backup complete", "Respaldo nocturno completado"],
    meta: "#ops · 2m ago",
    escalate: false,
  },
  {
    id: "github-ci",
    source: "GitHub CI",
    bg: "#e0f661",
    summary: ["main check failed on clippy gate", "Fallo de clippy en rama main"],
    meta: "PR #214 · 4m ago",
    escalate: true,
  },
  {
    id: "webhook",
    source: "Webhook",
    bg: "#9ec3d5",
    summary: ["Deploy preview health ping 200 OK", "Ping de preview 200 OK"],
    meta: "edge · 7m ago",
    escalate: false,
  },
] as const

function WatchersFeedWidget({ active, reduced }: { readonly active: boolean; readonly reduced: boolean }) {
  const { lang, t } = useLang()
  const [cursor, setCursor] = useState(0)
  const [triaged, setTriaged] = useState(true)

  useEffect(() => {
    if (!active || reduced) return
    let triageTimer: number | undefined
    const interval = window.setInterval(() => {
      setTriaged(false)
      setCursor((prev) => (prev + 1) % WATCHER_EVENTS.length)
      triageTimer = window.setTimeout(() => {
        setTriaged(true)
      }, 480)
    }, 2800)

    return () => {
      window.clearInterval(interval)
      if (triageTimer !== undefined) window.clearTimeout(triageTimer)
    }
  }, [active, reduced])

  const visibleEvents = [0, 1, 2].map((offset) => {
    const idx = (cursor - offset + WATCHER_EVENTS.length) % WATCHER_EVENTS.length
    return {
      item: WATCHER_EVENTS[idx] ?? DEFAULT_WATCHER_EVENT,
      isNewest: offset === 0,
      key: `${String(idx)}-${offset === 0 ? String(cursor) : "old"}`,
    }
  })

  return (
    <div className="relative flex h-full w-full flex-col justify-between overflow-hidden p-5 sm:p-6">
      <div className="flex items-center justify-between gap-2">
        <p className="text-[clamp(18px,calc(24*var(--spacing)),26px)] font-semibold leading-[1.08] tracking-[-0.025em] text-black/50">
          {t("Event watchers", "Watchers de eventos")}
        </p>
        <span className="rounded-full bg-white px-2.5 py-1 font-mono text-[10px] font-medium text-[#1c1c1a]">
          {t("Debounce 30s", "Debounce 30s")}
        </span>
      </div>

      <div className="relative mt-4 flex flex-1 flex-col justify-center gap-2.5" style={{ perspective: "900px" }}>
        {visibleEvents.map(({ item, isNewest, key }) => {
          const showBadge = !isNewest || triaged || reduced
          return (
            <div
              key={key}
              className="flex items-center gap-3 rounded-[14px] bg-white p-2.5 pr-3.5 shadow-[0_2px_12px_rgba(0,0,0,0.04)] transition-transform duration-500 ease-out"
              style={{
                transformOrigin: "50% 0%",
                transform: isNewest ? "perspective(700px) rotateX(0deg) translate3d(0,0,0)" : "translate3d(0,0,0)",
                animation: isNewest && active && !reduced ? "mh-watcher-flip 0.55s cubic-bezier(0.22, 1, 0.36, 1)" : undefined,
              }}
            >
              <div
                className="flex h-11 w-11 shrink-0 items-center justify-center rounded-[10px]"
                style={{ backgroundColor: item.bg }}
                aria-hidden="true"
              >
                <span className="font-mono text-[9px] font-bold uppercase text-black/75">
                  {item.source.slice(0, 2)}
                </span>
              </div>
              <div className="min-w-0 flex-1">
                <p className="truncate text-[13px] font-medium leading-snug text-[#1c1c1a]">
                  {lang === "es" ? item.summary[1] : item.summary[0]}
                </p>
                <p className="mt-0.5 font-mono text-[10px] text-[#77776f]">
                  {item.source} · {item.meta}
                </p>
              </div>
              <span
                className="shrink-0 rounded-[7px] px-2 py-1 text-[10px] font-semibold transition-all duration-300"
                style={{
                  backgroundColor: showBadge ? (item.escalate ? "#c4f041" : "#e8e8e4") : "#e8e8e4",
                  color: showBadge ? "#1c1c1a" : "#77776f",
                  transform: showBadge ? "scale(1)" : "scale(0.86)",
                }}
              >
                {showBadge
                  ? item.escalate
                    ? t("Escalate to Chief", "Escalar a Chief")
                    : t("Noise", "Ruido")
                  : "…"}
              </span>
            </div>
          )
        })}

        <div className="pointer-events-none absolute inset-x-0 bottom-0 h-8 bg-gradient-to-t from-[#f0f0f0] to-transparent" />
      </div>

      <p className="mt-3 font-mono text-[10px] uppercase tracking-[0.06em] text-[#6b6b66]">
        {t("Triage before waking Chief", "Filtra antes de despertar a Chief")}
      </p>
    </div>
  )
}

/* ----------------------------------------------------------------------------
   Widget 5/6: Chief & MCPJungle Chat
   ---------------------------------------------------------------------------- */

interface ChatScenario {
  readonly prompt: LocalizedPair
  readonly tools: readonly [string, string]
  readonly reply: LocalizedPair
  readonly memory: LocalizedPair
  readonly eyes: FoldEyesId
}

const DEFAULT_CHAT_SCENARIO: ChatScenario = {
  prompt: ["Check PR #214 CI and draft a Slack update", "Revisa el CI del PR #214 y prepara borrador en Slack"],
  tools: ["github · get_checks", "slack · create_draft"],
  reply: ["Checks are green. Ready-to-review draft saved in #eng.", "Checks en verde. Borrador listo guardado en #eng."],
  memory: ["Memory · Draft only for Slack", "Memoria · Solo borradores en Slack"],
  eyes: "happy",
}

const CHAT_SCENARIOS: readonly ChatScenario[] = [
  DEFAULT_CHAT_SCENARIO,
  {
    prompt: ["Why did checkout spike in Sentry?", "¿Por qué subieron los errores en Sentry?"],
    tools: ["linear · search_issues", "postgres · explain_query"],
    reply: ["Missing index on orders_idx caused 3s timeouts under load.", "Falta índice en orders_idx y causó timeouts de 3s."],
    memory: ["Memory · Add migration in #api-core", "Memoria · Agregar migración en #api-core"],
    eyes: "curious",
  },
  {
    prompt: ["Summarize tonight's release blockers", "Resume los bloqueos del lanzamiento de hoy"],
    tools: ["github · list_prs", "linear · list_cycle"],
    reply: ["1 blocker left: iOS localization check on PR #218.", "Queda 1 bloqueo: revisión EN/ES en iOS del PR #218."],
    memory: ["Memory · Require EN/ES parity", "Memoria · Exigir paridad EN/ES"],
    eyes: "focused",
  },
] as const

function ChiefMcpWidget({ active, reduced }: { readonly active: boolean; readonly reduced: boolean }) {
  const { lang, t } = useLang()
  const [scenarioIdx, setScenarioIdx] = useState(0)
  const [typedLen, setTypedLen] = useState(999)
  const [phase, setPhase] = useState<0 | 1 | 2>(2)

  const scenario = CHAT_SCENARIOS[scenarioIdx] ?? DEFAULT_CHAT_SCENARIO
  const fullPrompt = lang === "es" ? scenario.prompt[1] : scenario.prompt[0]

  useEffect(() => {
    if (!active || reduced) {
      return
    }

    let cancelled = false
    let typeTimer: number | undefined
    let toolTimer: number | undefined
    let replyTimer: number | undefined
    let nextTimer: number | undefined

    const run = (idx: number) => {
      if (cancelled) return
      const current = CHAT_SCENARIOS[idx] ?? DEFAULT_CHAT_SCENARIO
      const text = lang === "es" ? current.prompt[1] : current.prompt[0]
      setScenarioIdx(idx)
      setPhase(0)
      setTypedLen(0)

      let ch = 0
      typeTimer = window.setInterval(() => {
        ch += 2
        if (ch >= text.length) {
          setTypedLen(text.length)
          if (typeTimer !== undefined) window.clearInterval(typeTimer)
          toolTimer = window.setTimeout(() => {
            if (!cancelled) setPhase(1)
          }, 260)
          replyTimer = window.setTimeout(() => {
            if (!cancelled) setPhase(2)
          }, 1250)
          nextTimer = window.setTimeout(() => {
            run((idx + 1) % CHAT_SCENARIOS.length)
          }, 4300)
        } else {
          setTypedLen(ch)
        }
      }, 42)
    }

    const startTimer = window.setTimeout(() => {
      run(0)
    }, 120)

    return () => {
      cancelled = true
      window.clearTimeout(startTimer)
      if (typeTimer !== undefined) window.clearInterval(typeTimer)
      if (toolTimer !== undefined) window.clearTimeout(toolTimer)
      if (replyTimer !== undefined) window.clearTimeout(replyTimer)
      if (nextTimer !== undefined) window.clearTimeout(nextTimer)
    }
  }, [active, reduced, lang])

  const shownPrompt = !active || reduced ? fullPrompt : fullPrompt.slice(0, typedLen)

  return (
    <div className="relative flex h-full w-full flex-col justify-between p-5 sm:p-6">
      <div className="flex items-center justify-between gap-2">
        <p className="text-[clamp(18px,calc(24*var(--spacing)),26px)] font-semibold leading-[1.08] tracking-[-0.025em] text-black/50">
          Chief · MCPJungle
        </p>
        <span className="rounded-full bg-white px-2.5 py-1 font-mono text-[9.5px] text-[#6b6b66]">
          127.0.0.1:8080/mcp
        </span>
      </div>

      <div className="mt-4 flex flex-1 flex-col justify-center gap-3">
        {/* Owner prompt bubble */}
        <div className="ml-auto max-w-[85%] rounded-[15px] rounded-br-[4px] bg-white px-4 py-3 text-[13px] font-medium leading-snug text-[#1c1c1a] shadow-[0_2px_10px_rgba(0,0,0,0.04)]">
          {shownPrompt}
          {active && !reduced && phase === 0 ? (
            <span className="ml-0.5 inline-block h-3.5 w-[2px] translate-y-0.5 bg-black/70" />
          ) : null}
        </div>

        {/* Spinning-gear MCP tool chips */}
        <div
          className="flex flex-wrap items-center gap-2 transition-all duration-300"
          style={{
            opacity: phase >= 1 || !active || reduced ? 1 : 0,
            transform: phase >= 1 || !active || reduced ? "translate3d(0,0,0)" : "translate3d(0,6px,0)",
          }}
        >
          {scenario.tools.map((tool, i) => (
            <div
              key={tool}
              className="flex items-center gap-1.5 rounded-[9px] border border-[#e2e2dd] bg-white px-2.5 py-1.5 font-mono text-[10px] text-[#56564f]"
            >
              <svg
                width="13"
                height="13"
                viewBox="0 0 16 16"
                fill="none"
                aria-hidden="true"
                className={active && !reduced && phase === 1 ? "animate-spin" : undefined}
                style={{ color: i === 0 ? "#fa8e66" : "#9ec3d5", animationDuration: "1.6s" }}
              >
                <circle cx="8" cy="8" r="2.6" stroke="currentColor" strokeWidth="1.6" />
                <path
                  d="M8 1.5V3.2M8 12.8V14.5M1.5 8H3.2M12.8 8H14.5M3.4 3.4L4.6 4.6M11.4 11.4L12.6 12.6M12.6 3.4L11.4 4.6M4.6 11.4L3.4 12.6"
                  stroke="currentColor"
                  strokeWidth="1.6"
                  strokeLinecap="round"
                />
              </svg>
              <span>{tool}</span>
            </div>
          ))}
        </div>

        {/* Chief reply + distilled Memory pill */}
        <div
          className="flex items-start gap-3 rounded-[15px] bg-white p-3.5 shadow-[0_2px_12px_rgba(0,0,0,0.04)] transition-all duration-400"
          style={{
            opacity: phase >= 2 || !active || reduced ? 1 : 0,
            transform: phase >= 2 || !active || reduced ? "translate3d(0,0,0)" : "translate3d(0,8px,0)",
          }}
        >
          <div className="shrink-0 rounded-[10px] bg-[#f3bd77]/30 p-0.5">
            <MangoFoldAvatar
              shape="pocket"
              color="#f8c48d"
              eyes={scenario.eyes}
              hoverEyes="excited"
              size={34}
              seed="hl-chief-chat"
              animated={active && !reduced}
            />
          </div>
          <div className="min-w-0 flex-1">
            <p className="text-[13px] font-medium leading-snug text-[#1c1c1a]">
              {lang === "es" ? scenario.reply[1] : scenario.reply[0]}
            </p>
            <span className="mt-2 inline-flex items-center gap-1.5 rounded-full bg-[#c4f041]/55 px-2.5 py-0.5 font-mono text-[9.5px] font-medium text-[#1c1c1a]">
              <span className="h-1.5 w-1.5 rounded-full bg-black" />
              {lang === "es" ? scenario.memory[1] : scenario.memory[0]}
            </span>
          </div>
        </div>
      </div>

      <p className="mt-3 font-mono text-[10px] uppercase tracking-[0.06em] text-[#6b6b66]">
        {t("Shared gateway · Zero tool blocklists", "Gateway compartido · Sin bloqueos ocultos")}
      </p>
    </div>
  )
}

/* ----------------------------------------------------------------------------
   Widget 6/6: Bot Group Shared Tasks
   ---------------------------------------------------------------------------- */

interface GroupTaskRow {
  readonly id: string
  readonly handle: string
  readonly shape: FoldShapeId
  readonly color: string
  readonly eyes: FoldEyesId
  readonly title: LocalizedPair
}

const GROUP_TASKS: readonly GroupTaskRow[] = [
  {
    id: "sol",
    handle: "@Sol",
    shape: "slender",
    color: "#b494f0",
    eyes: "focused",
    title: ["Approve launch checklist", "Aprobar lista de lanzamiento"],
  },
  {
    id: "vera",
    handle: "@Vera",
    shape: "cloud",
    color: "#a3e0df",
    eyes: "curious",
    title: ["Verify campaign metrics", "Verificar métricas de campaña"],
  },
  {
    id: "mateo",
    handle: "@Mateo",
    shape: "star",
    color: "#8fb3f5",
    eyes: "happy",
    title: ["Draft changelog post", "Redactar notas de versión"],
  },
] as const

function BotGroupWidget({ active, reduced }: { readonly active: boolean; readonly reduced: boolean }) {
  const { lang, t } = useLang()
  const [completed, setCompleted] = useState(reduced ? 3 : 1)

  useEffect(() => {
    if (!active || reduced) return
    const timer = window.setInterval(() => {
      setCompleted((prev) => (prev >= 3 ? 0 : prev + 1))
    }, 1500)
    return () => {
      window.clearInterval(timer)
    }
  }, [active, reduced])

  const ratio = completed / GROUP_TASKS.length

  return (
    <div className="relative flex h-full w-full flex-col justify-between p-5 sm:p-6">
      <div className="flex items-center justify-between gap-2">
        <p className="text-[clamp(18px,calc(24*var(--spacing)),26px)] font-semibold leading-[1.08] tracking-[-0.025em] text-black/50">
          {t("Growth bot group", "Grupo Growth")}
        </p>
        <div className="flex items-center gap-1.5 rounded-full bg-white py-1 pl-1 pr-3 shadow-[0_2px_8px_rgba(0,0,0,0.04)]">
          <MangoFoldAvatar
            shape="slender"
            color="#b494f0"
            eyes="focused"
            hoverEyes="curious"
            size={24}
            seed="hl-group-sup"
            animated={active && !reduced}
          />
          <span className="text-[11px] font-medium text-[#1c1c1a]">@Sol · {t("Lead", "Líder")}</span>
        </div>
      </div>

      <div className="mt-4 flex flex-1 flex-col justify-center gap-2.5">
        {GROUP_TASKS.map((row, idx) => {
          const done = idx < completed
          return (
            <div
              key={row.id}
              className="flex items-center justify-between gap-3 rounded-[14px] bg-white px-3.5 py-3 shadow-[0_2px_10px_rgba(0,0,0,0.035)]"
            >
              <div className="flex min-w-0 items-center gap-3">
                <span
                  className="relative flex h-6 w-6 shrink-0 items-center justify-center rounded-[7px] border-2 transition-colors duration-300"
                  style={{
                    borderColor: done ? "#c4f041" : "rgba(0,0,0,0.16)",
                    backgroundColor: done ? "#c4f041" : "#ffffff",
                  }}
                  aria-hidden="true"
                >
                  <svg
                    width="14"
                    height="14"
                    viewBox="0 0 14 14"
                    fill="none"
                    className="transition-transform duration-300"
                    style={{ transform: done ? "scale(1)" : "scale(0)" }}
                  >
                    <path d="M3 7.2L5.8 10L11 4.2" stroke="#000" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" />
                  </svg>
                </span>
                <span
                  className="truncate text-[13.5px] font-medium tracking-[-0.01em] text-[#1c1c1a] transition-opacity duration-300"
                  style={{ opacity: done ? 0.42 : 1 }}
                >
                  {lang === "es" ? row.title[1] : row.title[0]}
                </span>
              </div>

              <div className="flex shrink-0 items-center gap-1.5 rounded-full bg-[#f0f0f0] py-0.5 pl-0.5 pr-2.5">
                <MangoFoldAvatar
                  shape={row.shape}
                  color={row.color}
                  eyes={done ? "happy" : row.eyes}
                  hoverEyes="excited"
                  size={24}
                  seed={`hl-grp-${row.id}`}
                  animated={active && !reduced}
                />
                <span className="font-mono text-[10px] font-medium text-[#1c1c1a]">{row.handle}</span>
              </div>
            </div>
          )
        })}
      </div>

      <div className="mt-4 flex items-center gap-3">
        <div className="h-2.5 flex-1 overflow-hidden rounded-full bg-black/10">
          <div
            className="h-full w-full origin-left rounded-full bg-black transition-transform duration-500 ease-out will-change-transform"
            style={{ transform: `scaleX(${String(ratio)})` }}
          />
        </div>
        <span className="shrink-0 font-mono text-[11px] font-medium tabular-nums text-[#1c1c1a]">
          {String(completed)}/3 {t("done", "listas")}
        </span>
      </div>
    </div>
  )
}

/* ----------------------------------------------------------------------------
   Card shell wrapping each widget with IntersectionObserver pause gating
   ---------------------------------------------------------------------------- */

function HighlightWidgetStage({
  index,
  reduced,
}: {
  readonly index: number
  readonly reduced: boolean
}) {
  const stageRef = useRef<HTMLDivElement>(null)
  const inView = useInView(stageRef, "80px 0px")

  return (
    <div
      ref={stageRef}
      className="relative aspect-[635/470] w-full max-w-[635px] overflow-hidden rounded-[20px] bg-[#f0f0f0]"
    >
      {index === 0 ? <ProviderGaugeWidget active={inView} reduced={reduced} /> : null}
      {index === 1 ? <DispatchKanbanWidget active={inView} reduced={reduced} /> : null}
      {index === 2 ? <RecurringTimelineWidget active={inView} reduced={reduced} /> : null}
      {index === 3 ? <WatchersFeedWidget active={inView} reduced={reduced} /> : null}
      {index === 4 ? <ChiefMcpWidget active={inView} reduced={reduced} /> : null}
      {index === 5 ? <BotGroupWidget active={inView} reduced={reduced} /> : null}
    </div>
  )
}

export function HighlightsSection() {
  const { lang, t } = useLang()
  const reduced = usePrefersReducedMotion()
  const sectionRef = useRef<HTMLElement>(null)
  const cardRefs = useRef<(HTMLElement | null)[]>([])
  const scrimRefs = useRef<(HTMLDivElement | null)[]>([])

  useEffect(() => {
    if (reduced) return
    ensureGsap()

    const section = sectionRef.current
    if (!section) return

    const mm = gsap.matchMedia()
    mm.add("(min-width: 1024px)", () => {
      const lastCard = cardRefs.current[HIGHLIGHT_CARDS.length - 1]
      if (!lastCard) return

      const ctx = gsap.context(() => {
        for (let i = 0; i < HIGHLIGHT_CARDS.length - 1; i++) {
          const card = cardRefs.current[i]
          const scrim = scrimRefs.current[i]
          if (!card) continue

          gsap.to(card, {
            scale: 0.86 + 0.025 * i,
            rotateX: -6,
            ease: "none",
            scrollTrigger: {
              trigger: card,
              start: `top ${String(15 + i * 3)}%`,
              endTrigger: lastCard,
              end: "top 6%",
              scrub: true,
              invalidateOnRefresh: true,
            },
          })

          if (scrim) {
            gsap.to(scrim, {
              opacity: Math.max(0.06, 0.24 - i * 0.04),
              ease: "none",
              scrollTrigger: {
                trigger: card,
                start: `top ${String(15 + i * 3)}%`,
                endTrigger: lastCard,
                end: "top 6%",
                scrub: true,
                invalidateOnRefresh: true,
              },
            })
          }
        }
      }, section)

      return () => {
        ctx.revert()
      }
    })

    return () => {
      mm.revert()
    }
  }, [reduced])

  return (
    <section
      id="highlights"
      ref={sectionRef}
      className="relative z-2 py-[var(--section)]"
      style={{
        paddingInline: "var(--cont)",
      }}
    >
      <style>{`
        @keyframes mh-watcher-flip {
          0% {
            opacity: 0;
            transform: perspective(700px) rotateX(-38deg) translate3d(0, -18px, 0);
          }
          100% {
            opacity: 1;
            transform: perspective(700px) rotateX(0deg) translate3d(0, 0, 0);
          }
        }
      `}</style>

      <div className="mx-auto mb-[clamp(40px,calc(76*var(--spacing)),84px)] max-w-[780px] text-center">
        <p className="loopsii-note mb-3 text-black/55">
          {t("Every detail orchestrated", "Cada detalle orquestado")}
        </p>
        <h2 className="loopsii-h2 text-black">
          {t("Everything around your agents, handled", "Todo alrededor de tus agentes, resuelto")}
        </h2>
      </div>

      <div
        className="mx-auto flex max-w-[1530px] flex-col gap-[clamp(20px,calc(30*var(--spacing)),34px)]"
        style={{ perspective: "2000px" }}
      >
        {HIGHLIGHT_CARDS.map((card, i) => {
          const isLast = i === HIGHLIGHT_CARDS.length - 1
          return (
            <article
              key={card.id}
              ref={(el) => {
                cardRefs.current[i] = el
              }}
              className={[
                "relative flex min-h-[540px] flex-col overflow-hidden rounded-[40px] bg-white shadow-[0_4px_45px_rgba(0,0,0,0.05)] will-change-transform lg:flex-row lg:items-stretch lg:rounded-[60px]",
                isLast ? "relative" : "lg:sticky",
              ].join(" ")}
              style={{
                top: isLast ? undefined : `calc(var(--nav-space) + 20px + ${String(i * 22)}px)`,
                transformOrigin: "top center",
                backfaceVisibility: "hidden",
              }}
            >
              {/* Left copy column */}
              <div className="flex flex-1 flex-col justify-between gap-10 p-7 sm:p-10 lg:py-[clamp(40px,calc(60*var(--spacing)),64px)] lg:pl-[clamp(40px,calc(72*var(--spacing)),80px)] lg:pr-[clamp(28px,calc(56*var(--spacing)),68px)]">
                <div>
                  <p className="mb-4 text-[clamp(22px,calc(30*var(--spacing)),32px)] font-medium italic leading-none tracking-[-0.02em] text-black">
                    {String(i + 1)}
                    <span className="text-[0.65em] text-black/45">/{String(HIGHLIGHT_CARDS.length)}</span>
                  </p>
                  <h3 className="loopsii-h4 max-w-[460px] font-semibold text-black">
                    {lang === "es" ? card.title[1] : card.title[0]}
                  </h3>
                  <p className="mt-4 max-w-[460px] text-[clamp(15px,calc(18*var(--spacing)),19px)] font-medium leading-[1.45] tracking-[-0.015em] text-black/65">
                    {lang === "es" ? card.lead[1] : card.lead[0]}
                  </p>
                </div>

                <ul className="m-0 list-none divide-y divide-black/15 p-0">
                  {card.points.map((pt) => (
                    <li
                      key={pt[0]}
                      className="flex items-center gap-3.5 py-3 text-[clamp(14px,calc(16*var(--spacing)),17px)] font-medium leading-[1.3] tracking-[-0.01em] text-black first:pt-0 last:pb-0"
                    >
                      <span className="h-[6px] w-[6px] shrink-0 bg-black" aria-hidden="true" />
                      <span>{lang === "es" ? pt[1] : pt[0]}</span>
                    </li>
                  ))}
                </ul>
              </div>

              {/* Right pastel widget stage */}
              <div
                className="flex w-full shrink-0 items-center justify-center p-5 sm:p-8 lg:w-[49.5%] lg:max-w-[755px] lg:p-[clamp(28px,calc(56*var(--spacing)),60px)]"
                style={{ backgroundColor: card.panelBg }}
              >
                <HighlightWidgetStage index={i} reduced={reduced} />
              </div>

              {/* GPU-composited scrim overlay for ScrollTrigger recession */}
              <div
                ref={(el) => {
                  scrimRefs.current[i] = el
                }}
                aria-hidden="true"
                className="pointer-events-none absolute inset-0 rounded-[40px] bg-black opacity-0 lg:rounded-[60px]"
              />
            </article>
          )
        })}
      </div>
    </section>
  )
}
