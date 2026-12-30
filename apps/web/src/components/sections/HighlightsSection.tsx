import { useEffect, useRef, useState } from "react"
import { MangoFoldAvatar, type FoldEyesId, type FoldShapeId } from "@/components/avatars"
import { useLang } from "@/i18n/lang"
import { ensureGsap, gsap, useInView, usePrefersReducedMotion } from "@/lib/motion"

type LocalizedPair = readonly [en: string, es: string]

interface HighlightCardMeta {
  readonly id: string
  readonly dark: boolean
  readonly title: LocalizedPair
  readonly lead: LocalizedPair
  readonly points: readonly LocalizedPair[]
}

const HIGHLIGHT_CARDS: readonly HighlightCardMeta[] = [
  {
    id: "bots-groups",
    dark: false,
    title: ["Bots & nested bot groups", "Bots y grupos anidados"],
    lead: [
      "Pin your top three bots, organize squads into nested groups without clutter counts, and let live activity sort the sidebar automatically.",
      "Fija tus tres bots principales, agrupa equipos anidados sin conteos ruidosos y deja que la actividad ordene la barra automáticamente.",
    ],
    points: [
      ["Top-3 pinned bots with status dots", "Top 3 fijados con puntos de estado"],
      ["Nested groups without counts", "Grupos anidados sin conteos"],
      ["Auto-sorted by live activity", "Orden automático por actividad"],
      ["Sleeping & working Fold avatars", "Avatares Fold activos y dormidos"],
    ],
  },
  {
    id: "schedules-watchers",
    dark: true,
    title: ["Schedules & per-bot watchers", "Horarios y watchers por bot"],
    lead: [
      "Every bot owns its own recurring schedule and event watchers—filtering Sentry, Slack, and webhook noise before waking up.",
      "Cada bot gestiona sus propios horarios y watchers, filtrando el ruido de Sentry, Slack y webhooks antes de despertarse.",
    ],
    points: [
      ["Interval, daily, weekly, monthly runs", "Intervalo, diario, semanal y mensual"],
      ["Scoped strictly to each bot", "Propios de cada bot, sin ruido global"],
      ["Filtered vs Wake bot triage", "Triaje Filtrado vs Despertar bot"],
      ["Draft replies only, never auto-send", "Solo borradores, nunca envío automático"],
    ],
  },
  {
    id: "drawer-journeys",
    dark: false,
    title: ["Floating deployed agents & journeys", "Agentes flotantes y journeys"],
    lead: [
      "Inspect delegated work inside a 24px rounded floating drawer with grouped tool calls, collapsible thinking, and Light/Dark Journey review pins.",
      "Revisa trabajo delegado en un cajón flotante de 24px con herramientas agrupadas, pensamiento plegable y pines de Journey Claro/Oscuro.",
    ],
    points: [
      ["24px rounded floating agent drawer", "Cajón flotante redondeado de 24px"],
      ["Grouped tool calls & duration", "Llamadas agrupadas con duración"],
      ["Minimalist collapsible thinking", "Pensamiento plegable minimalista"],
      ["Light & Dark UI Journey pins", "Pines de revisión en Claro y Oscuro"],
    ],
  },
  {
    id: "providers-sync",
    dark: true,
    title: ["Providers, memories & iPhone sync", "Proveedores, memorias y iPhone"],
    lead: [
      "Track rolling quota across Claude Code, Codex, Antigravity, OpenCode, and ZCode alongside distilled Memories and real-time iPhone sync.",
      "Sigue la cuota de Claude Code, Codex, Antigravity, OpenCode y ZCode junto a Memorias destiladas y sync en vivo con tu iPhone.",
    ],
    points: [
      ["Five providers in one calm gauge", "Cinco proveedores en un solo medidor"],
      ["Zero patched CLIs or hidden hooks", "Sin parchar CLIs ni hooks ocultos"],
      ["Self-learning Memories & Wiki", "Memorias y Wiki de autoaprendizaje"],
      ["Real-time iPhone companion sync", "Sincronización en tiempo real con iPhone"],
    ],
  },
] as const

/* ----------------------------------------------------------------------------
   Widget 1/4: Bots & Nested Bot Groups (#f5f5f3 stage)
   ---------------------------------------------------------------------------- */

interface PinnedBotSpec {
  readonly id: string
  readonly name: string
  readonly shape: FoldShapeId
  readonly color: string
  readonly eyes: FoldEyesId
  readonly workingOn: readonly number[]
}

const PINNED_BOTS: readonly PinnedBotSpec[] = [
  { id: "sol", name: "Sol", shape: "slender", color: "#b494f0", eyes: "focused", workingOn: [0, 2] },
  { id: "kira", name: "Kira", shape: "heart", color: "#f094d0", eyes: "happy", workingOn: [1] },
  { id: "nori", name: "Nori", shape: "escudo", color: "#a2e2bc", eyes: "curious", workingOn: [2] },
] as const

interface NestedMemberSpec {
  readonly id: string
  readonly handle: string
  readonly shape: FoldShapeId
  readonly color: string
  readonly role: LocalizedPair
  readonly activeStep: number
}

const GROWTH_MEMBERS: readonly NestedMemberSpec[] = [
  { id: "sol", handle: "@Sol", shape: "slender", color: "#b494f0", role: ["Lead", "Líder"], activeStep: 0 },
  { id: "vera", handle: "@Vera", shape: "cloud", color: "#a3e0df", role: ["Metrics", "Métricas"], activeStep: 1 },
  { id: "mateo", handle: "@Mateo", shape: "star", color: "#8fb3f5", role: ["Notes", "Notas"], activeStep: 2 },
] as const

interface MentionBeat {
  readonly from: string
  readonly to: string
  readonly text: LocalizedPair
  readonly growthFirst: boolean
}

const DEFAULT_MENTION_BEAT: MentionBeat = {
  from: "@Sol",
  to: "@Vera",
  text: ["Check Q4 funnel before release", "Revisa el embudo Q4 antes de lanzar"],
  growthFirst: true,
}

const MENTION_BEATS: readonly MentionBeat[] = [
  DEFAULT_MENTION_BEAT,
  {
    from: "@Vera",
    to: "@Mateo",
    text: ["Funnel verified, draft changelog ready", "Embudo verificado, borrador listo"],
    growthFirst: false,
  },
  {
    from: "@Mateo",
    to: "@Sol",
    text: ["Notes pinned in #growth for review", "Notas fijadas en #growth para revisión"],
    growthFirst: true,
  },
] as const

function BotsGroupsWidget({ active, reduced }: { readonly active: boolean; readonly reduced: boolean }) {
  const { lang, t } = useLang()
  const [step, setStep] = useState(0)

  useEffect(() => {
    if (!active || reduced) return
    const timer = window.setInterval(() => {
      setStep((prev) => (prev + 1) % MENTION_BEATS.length)
    }, 2900)
    return () => {
      window.clearInterval(timer)
    }
  }, [active, reduced])

  const beat = MENTION_BEATS[step] ?? DEFAULT_MENTION_BEAT
  const groupOrder = beat.growthFirst ? ["growth", "product"] : ["product", "growth"]

  return (
    <div className="relative flex h-full w-full flex-col justify-between p-5 sm:p-6">
      <div className="flex items-center justify-between gap-2">
        <p className="text-[clamp(17px,calc(22*var(--u)),24px)] font-semibold leading-[1.08] tracking-[-0.025em] text-[#1c1c1e]">
          {t("Bots sidebar", "Barra de Bots")}
        </p>
        <span className="font-mono text-[10px] uppercase tracking-[0.08em] text-[#6e6e73]">
          {t("Top 3 pinned", "Top 3 fijados")}
        </span>
      </div>

      {/* Top-3 pinned row — Fold avatars float directly on #f5f5f3 */}
      <div className="mt-3 grid grid-cols-3 gap-2 border-b border-[#e5e5e5] pb-3.5">
        {PINNED_BOTS.map((bot) => {
          const isWorking = bot.workingOn.includes(step)
          return (
            <div key={bot.id} className="flex flex-col items-center gap-1 py-1">
              <div className="relative flex items-center justify-center">
                <MangoFoldAvatar
                  shape={bot.shape}
                  color={bot.color}
                  eyes={isWorking ? bot.eyes : "sleepy"}
                  hoverEyes="excited"
                  sleeping={!isWorking}
                  size={40}
                  seed={`hl-pin-${bot.id}`}
                  animated={active && !reduced}
                />
                <span
                  aria-hidden="true"
                  className="absolute -bottom-0.5 -right-0.5 h-2 w-2 rounded-full border border-[#f5f5f3]"
                  style={{ backgroundColor: isWorking ? "#1c1c1e" : "#8e8e93" }}
                />
              </div>
              <span className="text-[11.5px] font-medium tracking-[-0.01em] text-[#1c1c1e]">{bot.name}</span>
              <span className="font-mono text-[9px] text-[#8e8e93]">
                {isWorking ? t("Working", "Activo") : t("Sleeping", "Dormido")}
              </span>
            </div>
          )
        })}
      </div>

      {/* Auto-sorting groups (ZERO bot counts!) */}
      <div className="relative my-3 h-[196px] overflow-hidden">
        {groupOrder.map((groupId, idx) => {
          const isGrowth = groupId === "growth"
          const yOffset = isGrowth
            ? idx === 0
              ? 0
              : 46
            : idx === 0
              ? 0
              : 150

          return (
            <div
              key={groupId}
              className="absolute inset-x-0 top-0 transition-transform duration-500 ease-[cubic-bezier(0.22,1,0.36,1)] will-change-transform"
              style={{ transform: `translate3d(0, ${String(yOffset)}px, 0)` }}
            >
              {isGrowth ? (
                <div className="border-b border-[#e5e5e5] pb-2">
                  <div className="flex items-center justify-between py-1">
                    <span className="text-[12.5px] font-semibold tracking-[-0.015em] text-[#1c1c1e]">
                      Growth
                    </span>
                    <span className="font-mono text-[9.5px] text-[#8e8e93]">
                      {idx === 0 ? t("now", "ahora") : "2m"}
                    </span>
                  </div>
                  <div className="mt-1 space-y-1.5 pl-4">
                    {GROWTH_MEMBERS.map((member) => {
                      const isSpeaking = step === member.activeStep
                      return (
                        <div
                          key={member.id}
                          className="flex items-center justify-between gap-2 py-0.5"
                        >
                          <div className="flex min-w-0 items-center gap-2.5">
                            <MangoFoldAvatar
                              shape={member.shape}
                              color={member.color}
                              eyes={isSpeaking ? "focused" : "sleepy"}
                              hoverEyes="excited"
                              sleeping={!isSpeaking}
                              size={26}
                              seed={`hl-nested-${member.id}`}
                              animated={active && !reduced}
                            />
                            <span
                              className="truncate text-[12px] tracking-[-0.01em]"
                              style={{
                                color: isSpeaking ? "#1c1c1e" : "#6e6e73",
                                fontWeight: isSpeaking ? 600 : 500,
                              }}
                            >
                              {member.handle}
                            </span>
                            <span className="truncate font-mono text-[9.5px] text-[#8e8e93]">
                              {lang === "es" ? member.role[1] : member.role[0]}
                            </span>
                          </div>
                          <span
                            className="h-1.5 w-1.5 shrink-0 rounded-full"
                            style={{ backgroundColor: isSpeaking ? "#1c1c1e" : "#d4d4d4" }}
                            aria-hidden="true"
                          />
                        </div>
                      )
                    })}
                  </div>
                </div>
              ) : (
                <div className="flex items-center justify-between border-b border-[#e5e5e5] py-2">
                  <div className="flex items-center gap-2.5">
                    <MangoFoldAvatar
                      shape="flower"
                      color="#f094d0"
                      eyes={beat.growthFirst ? "sleepy" : "curious"}
                      hoverEyes="happy"
                      sleeping={beat.growthFirst}
                      size={26}
                      seed="hl-group-product"
                      animated={active && !reduced}
                    />
                    <span className="text-[12.5px] font-semibold tracking-[-0.015em] text-[#1c1c1e]">
                      Product
                    </span>
                  </div>
                  <span className="font-mono text-[9.5px] text-[#8e8e93]">
                    {idx === 0 ? t("now", "ahora") : "6m"}
                  </span>
                </div>
              )}
            </div>
          )
        })}
      </div>

      {/* Live @mention reply strip */}
      <div className="flex items-center justify-between gap-3 rounded-[14px] border border-[#e5e5e5] bg-[#ffffff] px-3.5 py-2.5">
        <p className="min-w-0 truncate text-[12px] leading-snug text-[#1c1c1e]">
          <span className="font-mono text-[10.5px] font-semibold text-[#1c1c1e]">{beat.from}</span>
          <span className="mx-1 text-[#8e8e93]">→</span>
          <span className="font-mono text-[10.5px] text-[#6e6e73]">{beat.to}</span>
          <span className="ml-2 text-[#6e6e73]">{lang === "es" ? beat.text[1] : beat.text[0]}</span>
        </p>
        <span className="shrink-0 font-mono text-[9px] uppercase tracking-[0.06em] text-[#8e8e93]">
          {t("Live", "Vivo")}
        </span>
      </div>
    </div>
  )
}

/* ----------------------------------------------------------------------------
   Widget 2/4: Schedules & Per-Bot Watchers (#1c1c1e dark monochrome stage)
   ---------------------------------------------------------------------------- */

interface ScheduleBar {
  readonly id: string
  readonly title: LocalizedPair
  readonly bot: string
  readonly shape: FoldShapeId
  readonly color: string
  readonly leftPct: number
  readonly widthPct: number
  readonly finishAt: number
}

const SCHEDULE_BARS: readonly ScheduleBar[] = [
  {
    id: "recap",
    title: ["09:00 Recap", "09:00 Resumen"],
    bot: "@Sol",
    shape: "slender",
    color: "#b494f0",
    leftPct: 2,
    widthPct: 48,
    finishAt: 0.34,
  },
  {
    id: "triage",
    title: ["14:00 Triage", "14:00 Triaje"],
    bot: "@Vera",
    shape: "cloud",
    color: "#a3e0df",
    leftPct: 24,
    widthPct: 50,
    finishAt: 0.64,
  },
  {
    id: "digest",
    title: ["Fri Digest", "Resumen Vie"],
    bot: "@Mateo",
    shape: "star",
    color: "#8fb3f5",
    leftPct: 42,
    widthPct: 54,
    finishAt: 0.88,
  },
] as const

interface WatcherRow {
  readonly id: string
  readonly source: string
  readonly bot: string
  readonly shape: FoldShapeId
  readonly color: string
  readonly summary: LocalizedPair
  readonly wake: boolean
}

const WATCHER_ROWS: readonly WatcherRow[] = [
  {
    id: "sentry",
    source: "Sentry",
    bot: "@Sol",
    shape: "slender",
    color: "#b494f0",
    summary: ["Checkout timeout spike", "Pico de timeout en checkout"],
    wake: true,
  },
  {
    id: "slack-ops",
    source: "Slack #ops",
    bot: "@Vera",
    shape: "cloud",
    color: "#a3e0df",
    summary: ["Nightly backup OK", "Respaldo nocturno OK"],
    wake: false,
  },
  {
    id: "webhook",
    source: "Webhook",
    bot: "@Mateo",
    shape: "star",
    color: "#8fb3f5",
    summary: ["Preview ping 200 OK", "Ping preview 200 OK"],
    wake: false,
  },
] as const

const TIME_TICKS = ["08:00", "12:00", "16:00", "Fri"] as const

function SchedulesWatchersWidget({ active, reduced }: { readonly active: boolean; readonly reduced: boolean }) {
  const { lang, t } = useLang()
  const markerRef = useRef<HTMLDivElement>(null)
  const [doneCount, setDoneCount] = useState(reduced ? 2 : 0)
  const [focusRow, setFocusRow] = useState(0)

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
      const tl = gsap.timeline({ repeat: -1, repeatDelay: 0.7 })
      tl.to(progress, {
        p: 1,
        duration: 5.2,
        ease: "none",
        onUpdate: () => {
          marker.style.left = `${String(4 + progress.p * 90)}%`
          const nextDone = SCHEDULE_BARS.filter((bar) => progress.p >= bar.finishAt).length
          setDoneCount((prev) => (prev === nextDone ? prev : nextDone))
        },
      }).to(progress, {
        p: 0,
        duration: 0.45,
        ease: "power2.inOut",
        onUpdate: () => {
          marker.style.left = `${String(4 + progress.p * 90)}%`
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

  useEffect(() => {
    if (!active || reduced) return
    const timer = window.setInterval(() => {
      setFocusRow((prev) => (prev + 1) % WATCHER_ROWS.length)
    }, 2200)
    return () => {
      window.clearInterval(timer)
    }
  }, [active, reduced])

  return (
    <div className="relative flex h-full w-full flex-col justify-between p-5 sm:p-6">
      <div className="flex items-start justify-between gap-2">
        <div>
          <p className="text-[clamp(17px,calc(22*var(--u)),24px)] font-semibold leading-[1.08] tracking-[-0.025em] text-[#ffffff]">
            {t("Schedules & watchers", "Horarios y watchers")}
          </p>
          <p className="mt-1 font-mono text-[9.5px] uppercase tracking-[0.07em] text-[#8e8e93]">
            {t("Scoped per bot", "Propios de cada bot")}
          </p>
        </div>
        <span className="font-mono text-[12px] font-medium tabular-nums text-[#ededeb]">
          {String(doneCount)}/{String(SCHEDULE_BARS.length)}
        </span>
      </div>

      {/* Monochrome timeline */}
      <div className="relative mt-3 flex-1 overflow-hidden border-y border-[#3a3a3c] py-3">
        <div className="pointer-events-none absolute inset-x-0 inset-y-2 grid grid-cols-4">
          {TIME_TICKS.map((tick) => (
            <div key={tick} className="border-l border-dashed border-[#3a3a3c] first:border-l-0" />
          ))}
        </div>

        <div
          ref={markerRef}
          className="pointer-events-none absolute bottom-2 top-1.5 z-20 w-[1.5px] -translate-x-1/2 bg-[#ffffff] will-change-transform"
          style={{ left: "66%" }}
        >
          <span className="absolute -left-[2.75px] top-0 h-[7px] w-[7px] bg-[#ffffff]" />
        </div>

        <div className="relative z-10 flex h-full flex-col justify-center gap-3">
          {SCHEDULE_BARS.map((bar, idx) => {
            const isDone = doneCount > idx
            return (
              <div key={bar.id} className="relative flex h-9 items-center">
                <div
                  className="relative flex h-8 items-center justify-between gap-2 rounded-full border px-3 transition-colors duration-300"
                  style={{
                    marginLeft: `${String(bar.leftPct)}%`,
                    width: `${String(bar.widthPct)}%`,
                    borderColor: isDone ? "#ededeb" : "#3a3a3c",
                    backgroundColor: isDone ? "#ededeb" : "#1c1c1e",
                    color: isDone ? "#1c1c1e" : "#ededeb",
                  }}
                >
                  <span className="truncate text-[11px] font-semibold tracking-[-0.01em]">
                    {lang === "es" ? bar.title[1] : bar.title[0]}
                  </span>
                  <span
                    className="shrink-0 font-mono text-[9.5px]"
                    style={{ color: isDone ? "#3a3a3c" : "#8e8e93" }}
                  >
                    {bar.bot}
                  </span>
                </div>
              </div>
            )
          })}
        </div>
      </div>

      <div className="mt-1.5 grid grid-cols-4 text-center font-mono text-[9px] text-[#8e8e93]">
        {TIME_TICKS.map((tick) => (
          <span key={tick}>{tick === "Fri" ? t("Fri", "Vie") : tick}</span>
        ))}
      </div>

      {/* Per-bot Watcher triage rows — Fold avatars float directly on #1c1c1e */}
      <div className="mt-3 divide-y divide-[#3a3a3c]">
        {WATCHER_ROWS.map((row, idx) => {
          const isHighlighted = idx === focusRow
          const wakeBot = row.wake || (isHighlighted && row.id === "webhook")
          return (
            <div
              key={row.id}
              className="flex items-center justify-between gap-2.5 py-2 transition-opacity duration-300"
              style={{ opacity: isHighlighted ? 1 : 0.72 }}
            >
              <div className="flex min-w-0 items-center gap-2.5">
                <MangoFoldAvatar
                  shape={row.shape}
                  color={row.color}
                  eyes={wakeBot ? "focused" : "sleepy"}
                  hoverEyes="excited"
                  sleeping={!wakeBot}
                  size={26}
                  seed={`hl-watcher-${row.id}`}
                  animated={active && !reduced}
                />
                <div className="min-w-0">
                  <p className="truncate text-[12px] font-medium text-[#ffffff]">
                    {lang === "es" ? row.summary[1] : row.summary[0]}
                  </p>
                  <p className="truncate font-mono text-[9.5px] text-[#8e8e93]">
                    {row.source} → {row.bot}
                  </p>
                </div>
              </div>
              <span
                className="shrink-0 rounded-full px-2.5 py-0.5 font-mono text-[9.5px] font-medium"
                style={
                  wakeBot
                    ? { backgroundColor: "#ffffff", color: "#1c1c1e" }
                    : { backgroundColor: "transparent", color: "#8e8e93", border: "1px solid #3a3a3c" }
                }
              >
                {wakeBot ? t("Wake bot", "Despertar bot") : t("Filtered", "Filtrado")}
              </span>
            </div>
          )
        })}
      </div>
    </div>
  )
}

/* ----------------------------------------------------------------------------
   Widget 3/4: Floating Deployed Agents & Journeys (#f5f5f3 stage)
   ---------------------------------------------------------------------------- */

const TOOL_STEPS = [
  { tool: "read_file", target: "text.rs", ms: "0.4s" },
  { tool: "edit_file", target: "zoom.rs", ms: "0.6s" },
  { tool: "run_command", target: "cargo test", ms: "0.8s" },
  { tool: "capture_ui", target: "dark/light", ms: "0.3s" },
] as const

function DrawerJourneysWidget({ active, reduced }: { readonly active: boolean; readonly reduced: boolean }) {
  const { t } = useLang()
  const [toolsOpen, setToolsOpen] = useState(true)
  const [thinkingOpen, setThinkingOpen] = useState(false)
  const [journeyMode, setJourneyMode] = useState<"light" | "dark">("dark")

  useEffect(() => {
    if (!active || reduced) return
    let phase = 0
    const timer = window.setInterval(() => {
      phase = (phase + 1) % 4
      if (phase === 0) {
        setToolsOpen(true)
        setThinkingOpen(false)
        setJourneyMode("dark")
      } else if (phase === 1) {
        setToolsOpen(false)
        setThinkingOpen(true)
        setJourneyMode("light")
      } else if (phase === 2) {
        setToolsOpen(true)
        setThinkingOpen(true)
        setJourneyMode("dark")
      } else {
        setToolsOpen(true)
        setThinkingOpen(false)
        setJourneyMode("light")
      }
    }, 2500)

    return () => {
      window.clearInterval(timer)
    }
  }, [active, reduced])

  const darkJourney = journeyMode === "dark"

  return (
    <div className="relative flex h-full w-full flex-col justify-between gap-3 p-5 sm:p-6">
      <div className="flex items-center justify-between gap-2">
        <p className="text-[clamp(17px,calc(22*var(--u)),24px)] font-semibold leading-[1.08] tracking-[-0.025em] text-[#1c1c1e]">
          {t("Deployed agent drawer", "Cajón de agente")}
        </p>
        <span className="font-mono text-[9.5px] uppercase tracking-[0.07em] text-[#6e6e73]">
          24px · float
        </span>
      </div>

      {/* 24px rounded floating deployed-agent drawer */}
      <div className="flex flex-1 flex-col justify-between rounded-[24px] border border-[#e5e5e5] bg-[#ffffff] p-4 shadow-[0_14px_36px_rgba(28,28,30,0.07)]">
        {/* Drawer header — Fold avatar floats directly on #ffffff */}
        <div className="flex items-center justify-between gap-2 border-b border-[#e5e5e5] pb-3">
          <div className="flex min-w-0 items-center gap-2.5">
            <MangoFoldAvatar
              shape="petal"
              color="#91dcf2"
              eyes={thinkingOpen ? "thinking" : "focused"}
              hoverEyes="excited"
              size={34}
              seed="hl-drawer-agent"
              animated={active && !reduced}
            />
            <div className="min-w-0">
              <p className="truncate text-[13px] font-semibold tracking-[-0.015em] text-[#1c1c1e]">
                Kira
              </p>
              <p className="truncate font-mono text-[9.5px] text-[#8e8e93]">wt/font-zoom</p>
            </div>
          </div>
          <span className="shrink-0 rounded-full bg-[#ededeb] px-2.5 py-1 font-mono text-[9.5px] font-medium text-[#1c1c1e]">
            {t("Done · 2.1s", "Listo · 2.1s")}
          </span>
        </div>

        {/* Grouped tool calls */}
        <div className="my-2.5 space-y-2">
          <button
            type="button"
            onClick={() => {
              setToolsOpen((prev) => !prev)
            }}
            className="flex w-full cursor-pointer items-center justify-between rounded-[10px] border border-[#e5e5e5] bg-[#f5f5f3] px-3 py-2 text-left"
          >
            <span className="flex items-center gap-2 font-mono text-[10.5px] font-medium text-[#1c1c1e]">
              <svg
                width="10"
                height="10"
                viewBox="0 0 10 10"
                fill="none"
                aria-hidden="true"
                className="transition-transform duration-200"
                style={{ transform: toolsOpen ? "rotate(90deg)" : "rotate(0deg)" }}
              >
                <path
                  d="M3.5 2L6.5 5L3.5 8"
                  stroke="currentColor"
                  strokeWidth="1.5"
                  strokeLinecap="round"
                  strokeLinejoin="round"
                />
              </svg>
              {t("4 tools · 2.1s", "4 herramientas · 2.1s")}
            </span>
            <span className="font-mono text-[9px] uppercase tracking-[0.06em] text-[#6e6e73]">
              {toolsOpen ? t("Hide", "Ocultar") : t("Show", "Ver")}
            </span>
          </button>

          {toolsOpen ? (
            <div className="space-y-1 pl-3 font-mono text-[10px]">
              {TOOL_STEPS.map((item) => (
                <div key={item.tool} className="flex items-center justify-between text-[#6e6e73]">
                  <span className="truncate">
                    <span className="text-[#1c1c1e]">{item.tool}</span> · {item.target}
                  </span>
                  <span className="shrink-0 tabular-nums text-[#8e8e93]">{item.ms}</span>
                </div>
              ))}
            </div>
          ) : null}

          {/* Collapsible thinking toggle */}
          <button
            type="button"
            onClick={() => {
              setThinkingOpen((prev) => !prev)
            }}
            className="flex w-full cursor-pointer items-center justify-between border-t border-[#e5e5e5] pt-2 text-left"
          >
            <span className="font-mono text-[10px] text-[#6e6e73]">
              {thinkingOpen
                ? t("Hide thinking · 3.2s", "Ocultar pensamiento · 3.2s")
                : t("Thought for 3.2s", "Pensó por 3.2s")}
            </span>
            <span className="font-mono text-[10px] text-[#8e8e93]">{thinkingOpen ? "−" : "+"}</span>
          </button>

          {thinkingOpen ? (
            <p className="border-l-2 border-[#d4d4d4] pl-2.5 text-[11px] leading-snug text-[#6e6e73]">
              {t(
                "Scoped font zoom to text scale helper so chrome stays locked at 1.0x.",
                "Limité el zoom a la escala tipográfica para mantener la barra en 1.0x.",
              )}
            </p>
          ) : null}
        </div>
      </div>

      {/* Light/Dark Journey review pin bar */}
      <div
        className="flex items-center justify-between gap-2 rounded-[14px] border px-3 py-2 transition-colors duration-300"
        style={
          darkJourney
            ? { backgroundColor: "#1c1c1e", borderColor: "#3a3a3c", color: "#ededeb" }
            : { backgroundColor: "#ffffff", borderColor: "#e5e5e5", color: "#1c1c1e" }
        }
      >
        <div className="flex items-center gap-2 min-w-0">
          <span
            className="h-2 w-2 shrink-0 rounded-full"
            style={{ backgroundColor: darkJourney ? "#ffffff" : "#1c1c1e" }}
            aria-hidden="true"
          />
          <span className="truncate font-mono text-[10px]">
            {t("Journey pin #3 · contrast OK", "Pin Journey #3 · contraste OK")}
          </span>
        </div>
        <div
          className="flex shrink-0 items-center rounded-full border p-0.5 text-[9.5px] font-medium"
          style={{ borderColor: darkJourney ? "#3a3a3c" : "#e5e5e5" }}
        >
          <button
            type="button"
            onClick={() => {
              setJourneyMode("light")
            }}
            className="cursor-pointer rounded-full px-2 py-0.5 transition-colors"
            style={
              !darkJourney
                ? { backgroundColor: "#1c1c1e", color: "#ffffff" }
                : { color: "#8e8e93" }
            }
          >
            {t("Light", "Claro")}
          </button>
          <button
            type="button"
            onClick={() => {
              setJourneyMode("dark")
            }}
            className="cursor-pointer rounded-full px-2 py-0.5 transition-colors"
            style={
              darkJourney
                ? { backgroundColor: "#ffffff", color: "#1c1c1e" }
                : { color: "#6e6e73" }
            }
          >
            {t("Dark", "Oscuro")}
          </button>
        </div>
      </div>
    </div>
  )
}

/* ----------------------------------------------------------------------------
   Widget 4/4: Providers, Memories & iPhone Sync (#1c1c1e dark monochrome stage)
   ---------------------------------------------------------------------------- */

interface UsageSnapshot {
  readonly claude: number
  readonly codex: number
  readonly antigravity: number
  readonly opencode: number
  readonly zcode: number
  readonly eyes: FoldEyesId
  readonly memory: LocalizedPair
}

const DEFAULT_USAGE: UsageSnapshot = {
  claude: 24,
  codex: 16,
  antigravity: 14,
  opencode: 9,
  zcode: 7,
  eyes: "calm",
  memory: ["Memory · Draft only for Slack", "Memoria · Solo borradores en Slack"],
}

const USAGE_SNAPSHOTS: readonly UsageSnapshot[] = [
  DEFAULT_USAGE,
  {
    claude: 29,
    codex: 13,
    antigravity: 17,
    opencode: 10,
    zcode: 8,
    eyes: "focused",
    memory: ["Wiki · Require EN/ES parity on PR", "Wiki · Exigir paridad EN/ES en PR"],
  },
  {
    claude: 18,
    codex: 22,
    antigravity: 11,
    opencode: 7,
    zcode: 6,
    eyes: "happy",
    memory: ["Memory · Ephemeral 4c/8GiB checks", "Memoria · Checks efímeros 4c/8GiB"],
  },
] as const

const GAUGE_ARC = "M 34 190 A 176 176 0 0 1 386 190"
const PROVIDER_COLORS = ["#ffffff", "#d4d4d4", "#8e8e93", "#6e6e73", "#ededeb"] as const
const PROVIDER_LABELS = ["Claude Code", "Codex", "Antigravity", "OpenCode", "ZCode"] as const

function ProvidersSyncWidget({ active, reduced }: { readonly active: boolean; readonly reduced: boolean }) {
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
    zcode: snapshot.zcode,
  })

  useEffect(() => {
    const applyValues = () => {
      const v = valuesRef.current
      const list = [v.claude, v.codex, v.antigravity, v.opencode, v.zcode]
      const total = Math.min(98, list.reduce((sum, n) => sum + n, 0))
      const deg = -180 * (1 - total / 100)
      if (needleRef.current) {
        needleRef.current.style.transform = `rotate(${String(deg)}deg)`
      }
      if (readoutRef.current) {
        readoutRef.current.textContent = `${String(Math.round(total))}%`
      }
      let offset = 0
      for (let i = 0; i < 5; i++) {
        const el = segRefs.current[i]
        const val = list[i] ?? 0
        const visible = Math.max(0, val - 0.9)
        if (el) {
          el.setAttribute("stroke-dasharray", `${String(visible)} 100`)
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
      zcode: target.zcode,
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

  const counts = [
    snapshot.claude,
    snapshot.codex,
    snapshot.antigravity,
    snapshot.opencode,
    snapshot.zcode,
  ] as const
  const totalUsed = counts.reduce((sum, n) => sum + n, 0)

  return (
    <div className="relative flex h-full w-full flex-col justify-between p-5 sm:p-6">
      <div className="flex items-start justify-between gap-2">
        <div>
          <p className="text-[clamp(17px,calc(22*var(--u)),24px)] font-semibold leading-[1.08] tracking-[-0.025em] text-[#ffffff]">
            {t("Provider quota", "Cuota de proveedores")}
          </p>
          <p className="mt-1 font-mono text-[9.5px] uppercase tracking-[0.07em] text-[#8e8e93]">
            {t("5 providers · rolling window", "5 proveedores · ventana móvil")}
          </p>
        </div>
        <span className="inline-flex items-center gap-1.5 font-mono text-[10px] text-[#ededeb]">
          <svg width="11" height="14" viewBox="0 0 11 14" fill="none" aria-hidden="true">
            <rect x="1" y="1" width="9" height="12" rx="2" stroke="currentColor" strokeWidth="1.2" />
            <line x1="4" y1="10.5" x2="7" y2="10.5" stroke="currentColor" strokeWidth="1.2" strokeLinecap="round" />
          </svg>
          {t("iPhone sync", "Sync iPhone")}
        </span>
      </div>

      {/* Monochrome semicircle usage gauge */}
      <div className="relative mx-auto my-1 w-full max-w-[390px]">
        <svg viewBox="0 0 420 206" className="block w-full overflow-visible" aria-hidden="true">
          <path d={GAUGE_ARC} fill="none" stroke="#3a3a3c" strokeWidth="36" pathLength={100} />
          {PROVIDER_COLORS.map((hex, i) => (
            <path
              key={PROVIDER_LABELS[i] ?? hex}
              ref={(el) => {
                segRefs.current[i] = el
              }}
              d={GAUGE_ARC}
              fill="none"
              stroke={hex}
              strokeWidth="36"
              pathLength={100}
              strokeDasharray="0 100"
              strokeDashoffset="0"
            />
          ))}
          <line
            ref={needleRef}
            x1="210"
            y1="190"
            x2="398"
            y2="190"
            stroke="#ffffff"
            strokeWidth="1.8"
            strokeDasharray="4 4"
            strokeOpacity="0.55"
            style={{
              transformOrigin: "210px 190px",
              transform: `rotate(${String(-180 * (1 - totalUsed / 100))}deg)`,
            }}
          />
          <circle cx="210" cy="190" r="4.5" fill="#ffffff" />
        </svg>

        <div className="pointer-events-none absolute inset-x-0 bottom-[13%] flex flex-col items-center">
          <span
            ref={readoutRef}
            className="text-[clamp(28px,calc(42*var(--u)),44px)] font-bold leading-none tracking-[-0.03em] text-[#ffffff] tabular-nums"
          >
            {String(totalUsed)}%
          </span>
          <span className="mt-1 font-mono text-[9.5px] uppercase tracking-[0.06em] text-[#8e8e93]">
            {t("combined usage", "uso combinado")}
          </span>
        </div>
      </div>

      {/* 5-provider legend */}
      <div className="flex flex-wrap items-center justify-between gap-x-2.5 gap-y-1.5 border-y border-[#3a3a3c] py-2.5">
        {PROVIDER_LABELS.map((label, i) => (
          <div key={label} className="flex items-center gap-1.5 text-[10.5px]">
            <span
              className="h-2 w-2 shrink-0 rounded-[2px] border border-[#3a3a3c]"
              style={{ backgroundColor: PROVIDER_COLORS[i] ?? "#ffffff" }}
            />
            <span className="text-[#8e8e93]">{label}</span>
            <span className="font-mono text-[10px] tabular-nums text-[#ededeb]">
              {String(counts[i] ?? 0)}%
            </span>
          </div>
        ))}
      </div>

      {/* Distilled Memory pill + floating Fold avatar directly on #1c1c1e */}
      <div className="mt-3 flex items-center gap-3">
        <MangoFoldAvatar
          shape="pocket"
          color="#f8c48d"
          eyes={snapshot.eyes}
          hoverEyes="excited"
          size={36}
          seed="hl-memory-bot"
          animated={active && !reduced}
        />
        <span className="inline-flex min-w-0 items-center gap-2 rounded-full border border-[#3a3a3c] px-3 py-1.5 font-mono text-[10px] text-[#ededeb]">
          <span className="h-1.5 w-1.5 shrink-0 rounded-full bg-[#ffffff]" aria-hidden="true" />
          <span className="truncate">{lang === "es" ? snapshot.memory[1] : snapshot.memory[0]}</span>
        </span>
      </div>
    </div>
  )
}

/* ----------------------------------------------------------------------------
   Card stage wrapper with IntersectionObserver offscreen pause gating
   ---------------------------------------------------------------------------- */

function HighlightWidgetStage({
  index,
  dark,
  reduced,
}: {
  readonly index: number
  readonly dark: boolean
  readonly reduced: boolean
}) {
  const stageRef = useRef<HTMLDivElement>(null)
  const inView = useInView(stageRef, "80px 0px")

  return (
    <div
      ref={stageRef}
      className="relative aspect-[635/470] w-full max-w-[635px] overflow-hidden"
      style={{ backgroundColor: dark ? "#1c1c1e" : "#f5f5f3" }}
    >
      {index === 0 ? <BotsGroupsWidget active={inView} reduced={reduced} /> : null}
      {index === 1 ? <SchedulesWatchersWidget active={inView} reduced={reduced} /> : null}
      {index === 2 ? <DrawerJourneysWidget active={inView} reduced={reduced} /> : null}
      {index === 3 ? <ProvidersSyncWidget active={inView} reduced={reduced} /> : null}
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
            scale: 0.88 + 0.03 * i,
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
              opacity: Math.max(0.06, 0.22 - i * 0.05),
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
      className="relative z-2 bg-[#ffffff] py-[var(--section)]"
      style={{
        paddingInline: "var(--cont)",
      }}
    >
      <div className="mx-auto mb-[clamp(40px,calc(72*var(--u)),80px)] max-w-[780px] text-center">
        <p className="loopsii-note mb-3 text-[#6e6e73]">
          {t("Every detail orchestrated", "Cada detalle orquestado")}
        </p>
        <h2 className="loopsii-h2 text-[#1c1c1e]">
          {t("Everything around your bots, handled", "Todo alrededor de tus bots, resuelto")}
        </h2>
      </div>

      <div
        className="mx-auto flex max-w-[1530px] flex-col gap-[clamp(20px,calc(30*var(--u)),34px)]"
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
                "relative flex min-h-[510px] flex-col overflow-hidden rounded-[32px] border border-[#e5e5e5] bg-[#ffffff] shadow-[0_8px_40px_rgba(28,28,30,0.05)] will-change-transform lg:flex-row lg:items-stretch lg:rounded-[44px]",
                isLast ? "relative" : "lg:sticky",
              ].join(" ")}
              style={{
                top: isLast ? undefined : `calc(var(--nav-space) + 20px + ${String(i * 22)}px)`,
                transformOrigin: "top center",
                backfaceVisibility: "hidden",
              }}
            >
              {/* Left monochrome copy column */}
              <div className="flex flex-1 flex-col justify-between gap-10 p-7 sm:p-10 lg:py-[clamp(36px,calc(56*var(--u)),60px)] lg:pl-[clamp(36px,calc(68*var(--u)),76px)] lg:pr-[clamp(28px,calc(52*var(--u)),64px)]">
                <div>
                  <p className="mb-4 text-[clamp(22px,calc(30*var(--u)),32px)] font-medium italic leading-none tracking-[-0.02em] text-[#1c1c1e]">
                    {String(i + 1)}
                    <span className="text-[0.65em] text-[#8e8e93]">/{String(HIGHLIGHT_CARDS.length)}</span>
                  </p>
                  <h3 className="loopsii-h4 max-w-[460px] font-semibold text-[#1c1c1e]">
                    {lang === "es" ? card.title[1] : card.title[0]}
                  </h3>
                  <p className="mt-4 max-w-[460px] text-[clamp(15px,calc(18*var(--u)),19px)] font-medium leading-[1.45] tracking-[-0.015em] text-[#6e6e73]">
                    {lang === "es" ? card.lead[1] : card.lead[0]}
                  </p>
                </div>

                <ul className="m-0 list-none divide-y divide-[#e5e5e5] p-0">
                  {card.points.map((pt) => (
                    <li
                      key={pt[0]}
                      className="flex items-center gap-3.5 py-3 text-[clamp(14px,calc(16*var(--u)),17px)] font-medium leading-[1.3] tracking-[-0.01em] text-[#1c1c1e] first:pt-0 last:pb-0"
                    >
                      <span className="h-[6px] w-[6px] shrink-0 bg-[#1c1c1e]" aria-hidden="true" />
                      <span>{lang === "es" ? pt[1] : pt[0]}</span>
                    </li>
                  ))}
                </ul>
              </div>

              {/* Right alternating monochrome stage */}
              <div
                className={[
                  "flex w-full shrink-0 items-center justify-center border-t p-5 sm:p-8 lg:w-[50%] lg:max-w-[760px] lg:border-l lg:border-t-0 lg:p-[clamp(24px,calc(44*var(--u)),48px)]",
                  card.dark
                    ? "border-[#3a3a3c] bg-[#1c1c1e]"
                    : "border-[#e5e5e5] bg-[#f5f5f3]",
                ].join(" ")}
              >
                <HighlightWidgetStage index={i} dark={card.dark} reduced={reduced} />
              </div>

              {/* GPU-composited monochrome scrim overlay for ScrollTrigger recession */}
              <div
                ref={(el) => {
                  scrimRefs.current[i] = el
                }}
                aria-hidden="true"
                className="pointer-events-none absolute inset-0 rounded-[32px] bg-[#1c1c1e] opacity-0 lg:rounded-[44px]"
              />
            </article>
          )
        })}
      </div>
    </section>
  )
}
