import { useEffect, useMemo, useRef, useState } from "react"
import { AnimatePresence, motion } from "motion/react"
import {
  MangoFoldAvatar,
  type FoldEyesId,
  type FoldShapeId,
} from "@/components/avatars"
import { AppleIcon, GitHubMark } from "@/components/icons/brand-icons"
import { LoopsiiButton } from "@/components/ui/LoopsiiButton"
import { GITHUB_URL, RELEASES_URL, TESTFLIGHT_URL } from "@/data/links"
import { useLang } from "@/i18n/lang"
import { cn } from "@/lib/cn"
import {
  ensureGsap,
  useInView,
  usePrefersReducedMotion,
} from "@/lib/motion"

interface ToolPoolEntry {
  readonly en: string
  readonly es: string
  readonly priceYr: number
}

interface FragmentedToolSpec {
  readonly id: string
  readonly color: string
  readonly shape: FoldShapeId
  readonly avatarColor: string
  readonly eyes: FoldEyesId
  readonly hoverEyes: FoldEyesId
  readonly roleEn: string
  readonly roleEs: string
  readonly gridClass: string
  readonly linkKey?: "terminals-cron" | "cloud-shots" | "webhooks-shots" | "shots-cron"
  readonly pool: readonly ToolPoolEntry[]
}

const FRAGMENTED_TOOLS: readonly FragmentedToolSpec[] = [
  {
    id: "terminals",
    color: "#bce6fa",
    shape: "slender",
    avatarColor: "#8fb3f5",
    eyes: "confused",
    hoverEyes: "shook",
    roleEn: "Ad-hoc agent shells",
    roleEs: "Terminales sueltas",
    gridClass: "lg:col-start-1 lg:row-start-1 sm:col-start-1 sm:row-start-1 col-start-1 row-start-1",
    linkKey: "terminals-cron",
    pool: [
      { en: "Terminal tabs", es: "Pestañas terminal", priceYr: 0 },
      { en: "tmux panes", es: "Paneles tmux", priceYr: 0 },
      { en: "SSH loops", es: "Sesiones SSH", priceYr: 0 },
      { en: "Split shells", es: "Shells divididas", priceYr: 0 },
    ],
  },
  {
    id: "cloud",
    color: "#9ec3d5",
    shape: "cloud",
    avatarColor: "#a3e0df",
    eyes: "skeptical",
    hoverEyes: "worried",
    roleEn: "Isolated web sessions",
    roleEs: "Sesiones web aisladas",
    gridClass: "lg:col-start-3 lg:row-start-1 sm:col-start-3 sm:row-start-1 col-start-2 row-start-1",
    linkKey: "cloud-shots",
    pool: [
      { en: "Cloud agent UIs", es: "Interfaces cloud", priceYr: 240 },
      { en: "Web sandboxes", es: "Sandboxes web", priceYr: 300 },
      { en: "Hosted IDEs", es: "IDEs en la nube", priceYr: 228 },
    ],
  },
  {
    id: "cron",
    color: "#c4f041",
    shape: "diamond",
    avatarColor: "#d4ed95",
    eyes: "worried",
    hoverEyes: "angry",
    roleEn: "Disconnected jobs",
    roleEs: "Tareas desconectadas",
    gridClass: "lg:col-start-2 lg:row-start-2 sm:col-start-2 sm:row-start-2 col-start-1 row-start-2",
    linkKey: "terminals-cron",
    pool: [
      { en: "Cron servers", es: "Servidores cron", priceYr: 144 },
      { en: "VPS timers", es: "Timers en VPS", priceYr: 120 },
      { en: "Retry scripts", es: "Scripts de reintento", priceYr: 168 },
    ],
  },
  {
    id: "shots",
    color: "#fa8e66",
    shape: "petal",
    avatarColor: "#f29191",
    eyes: "thinking",
    hoverEyes: "confused",
    roleEn: "Manual UI review",
    roleEs: "Revisión UI manual",
    gridClass: "lg:col-start-4 lg:row-start-2 sm:col-start-4 sm:row-start-2 col-start-2 row-start-2",
    linkKey: "shots-cron",
    pool: [
      { en: "Screenshot tools", es: "Apps de capturas", priceYr: 120 },
      { en: "Manual PNGs", es: "PNGs manuales", priceYr: 96 },
      { en: "Diff link apps", es: "Links de diffs", priceYr: 156 },
    ],
  },
  {
    id: "webhooks",
    color: "#f3bd77",
    shape: "star",
    avatarColor: "#f8c48d",
    eyes: "angry",
    hoverEyes: "shook",
    roleEn: "Fragile alert relays",
    roleEs: "Relays de alertas",
    gridClass: "lg:col-start-3 lg:row-start-3 sm:col-start-3 sm:row-start-3 col-start-1 row-start-3",
    linkKey: "webhooks-shots",
    pool: [
      { en: "Webhook glue", es: "Scripts webhook", priceYr: 228 },
      { en: "Bot relay glue", es: "Bots intermedios", priceYr: 192 },
      { en: "Alert pipes", es: "Pipes de alertas", priceYr: 264 },
    ],
  },
  {
    id: "mcp",
    color: "#aac2aa",
    shape: "heart",
    avatarColor: "#f094d0",
    eyes: "sleepy",
    hoverEyes: "skeptical",
    roleEn: "Duplicate secrets",
    roleEs: "Claves duplicadas",
    gridClass: "lg:col-start-1 lg:row-start-3 sm:col-start-1 sm:row-start-3 col-start-2 row-start-3",
    linkKey: "terminals-cron",
    pool: [
      { en: "Per-tool MCP JSONs", es: "JSONs MCP sueltos", priceYr: 168 },
      { en: "Copied .env files", es: "Archivos .env", priceYr: 120 },
      { en: "Drift configs", es: "Configs repetidas", priceYr: 144 },
    ],
  },
]

interface ConnectorSpec {
  readonly id: "terminals-cron" | "cloud-shots" | "webhooks-shots" | "shots-cron"
  readonly path: string
  readonly arrow: string
  readonly noteEn: string
  readonly noteEs: string
  readonly noteGridClass: string
}

const CONNECTORS: readonly ConnectorSpec[] = [
  {
    id: "terminals-cron",
    path: "M99 58 C127 58 150 76 150 100",
    arrow: "M145 94 L150 101 L155 94",
    noteEn: "copy context by hand",
    noteEs: "copia el contexto a mano",
    noteGridClass: "col-start-2 row-start-1",
  },
  {
    id: "cloud-shots",
    path: "M299 58 C327 58 350 76 350 100",
    arrow: "M345 94 L350 101 L355 94",
    noteEn: "re-upload screenshots",
    noteEs: "vuelve a subir capturas",
    noteGridClass: "col-start-4 row-start-1",
  },
  {
    id: "webhooks-shots",
    path: "M299 242 C327 242 350 224 350 200",
    arrow: "M345 206 L350 199 L355 206",
    noteEn: "route alerts manually",
    noteEs: "enruta alertas a mano",
    noteGridClass: "col-start-4 row-start-3",
  },
  {
    id: "shots-cron",
    path: "M301 154 C272 192 228 192 199 154",
    arrow: "M200 162 L198 153 L207 156",
    noteEn: "re-run failed checks",
    noteEs: "reintenta pruebas fallidas",
    noteGridClass: "col-start-3 row-start-2",
  },
]

interface OrbitPillSpec {
  readonly id: string
  readonly en: string
  readonly es: string
  readonly angleDeg: number
}

const ORBIT_PILLS: readonly OrbitPillSpec[] = [
  { id: "chief", en: "Chief", es: "Chief", angleDeg: -90 },
  { id: "worktrees", en: "Worktrees", es: "Worktrees", angleDeg: -30 },
  { id: "groups", en: "Bot Groups", es: "Grupos de Bots", angleDeg: 30 },
  { id: "journeys", en: "Journeys", es: "Journeys", angleDeg: 90 },
  { id: "watchers", en: "Watchers", es: "Watchers", angleDeg: 150 },
  { id: "mcpjungle", en: "MCPJungle", es: "MCPJungle", angleDeg: 210 },
]

const BANNER_AVATARS: readonly {
  readonly id: string
  readonly shape: FoldShapeId
  readonly color: string
  readonly eyes: FoldEyesId
  readonly hoverEyes: FoldEyesId
}[] = [
  { id: "chief", shape: "pocket", color: "#18181b", eyes: "happy", hoverEyes: "excited" },
  { id: "sol", shape: "slender", color: "#b494f0", eyes: "focused", hoverEyes: "happy" },
  { id: "nori", shape: "escudo", color: "#ffffff", eyes: "calm", hoverEyes: "wink" },
  { id: "vera", shape: "cloud", color: "#bce6fa", eyes: "curious", hoverEyes: "excited" },
]

const DEFAULT_TOOL_ENTRY: ToolPoolEntry = {
  en: "Terminal tabs",
  es: "Pestañas terminal",
  priceYr: 0,
}

const ORBIT_RADIUS_PCT = 44

export function StackSection() {
  const { lang, t } = useLang()
  const reducedMotion = usePrefersReducedMotion()

  const sectionRef = useRef<HTMLElement | null>(null)
  const gridRef = useRef<HTMLDivElement | null>(null)
  const offerRef = useRef<HTMLDivElement | null>(null)
  const bannerRef = useRef<HTMLDivElement | null>(null)
  const stemRef = useRef<HTMLDivElement | null>(null)
  const orbitRingRef = useRef<HTMLDivElement | null>(null)
  const orbitSvgRef = useRef<SVGSVGElement | null>(null)
  const orbitPillRefs = useRef<(HTMLSpanElement | null)[]>([])
  const orbitWrapRef = useRef<HTMLDivElement | null>(null)
  const hLineRefs = useRef<(HTMLDivElement | null)[]>([])
  const vLineRefs = useRef<(HTMLDivElement | null)[]>([])
  const cardRefs = useRef<(HTMLDivElement | null)[]>([])
  const badgeRef = useRef<HTMLDivElement | null>(null)
  const stemDotRef = useRef<HTMLDivElement | null>(null)
  const offerCardRef = useRef<HTMLDivElement | null>(null)
  const toolsCountRef = useRef<HTMLSpanElement | null>(null)
  const toolsLabelRef = useRef<HTMLParagraphElement | null>(null)
  const offerCostRef = useRef<HTMLSpanElement | null>(null)

  const inViewGrid = useInView(gridRef, "120px 0px")
  const inViewOrbit = useInView(orbitWrapRef, "80px 0px")
  const inViewOffer = useInView(offerRef, "40px 0px")
  const inViewBanner = useInView(bannerRef, "80px 0px")

  // Slot-machine indices for each of the 6 cards
  const [poolIndices, setPoolIndices] = useState<readonly number[]>([0, 0, 0, 0, 0, 0])
  const [hoveredCardId, setHoveredCardId] = useState<string | null>(null)
  const [activeLinkKey, setActiveLinkKey] = useState<ConnectorSpec["id"] | null>(null)

  const liveTotal = useMemo(() => {
    return FRAGMENTED_TOOLS.reduce((sum, tool, idx) => {
      const poolIdx = (poolIndices[idx] ?? 0) % tool.pool.length
      return sum + (tool.pool[poolIdx]?.priceYr ?? 0)
    }, 0)
  }, [poolIndices])

  // Slot-machine cycling every 2.6s (one card at a time, skips hovered card, paused offscreen / reduced-motion)
  const turnRef = useRef(0)
  const hoveredRef = useRef<string | null>(null)
  useEffect(() => {
    hoveredRef.current = hoveredCardId
  }, [hoveredCardId])

  useEffect(() => {
    if (!inViewGrid || reducedMotion) return
    const timer = window.setInterval(() => {
      for (let attempt = 0; attempt < FRAGMENTED_TOOLS.length; attempt += 1) {
        const candidateIdx = (turnRef.current + attempt) % FRAGMENTED_TOOLS.length
        const tool = FRAGMENTED_TOOLS[candidateIdx]
        if (!tool || tool.id === hoveredRef.current) continue
        turnRef.current = (candidateIdx + 1) % FRAGMENTED_TOOLS.length
        setPoolIndices((prev) => {
          const next = [...prev]
          next[candidateIdx] = ((next[candidateIdx] ?? 0) + 1) % tool.pool.length
          return next
        })
        break
      }
    }, 2600)
    return () => {
      window.clearInterval(timer)
    }
  }, [inViewGrid, reducedMotion])

  // Continuous stepped +60° orbit every 2.4s (power3.inOut), direct DOM updates = 0 React re-renders
  useEffect(() => {
    if (!inViewOrbit || reducedMotion) return
    const gsap = ensureGsap()
    const state = { angle: 0 }
    const applyOrbit = (deg: number) => {
      if (orbitSvgRef.current) {
        orbitSvgRef.current.style.transform = `rotate(${String(deg)}deg) translateZ(0)`
      }
      ORBIT_PILLS.forEach((pill, i) => {
        const el = orbitPillRefs.current[i]
        if (!el) return
        const rad = ((pill.angleDeg + deg) * Math.PI) / 180
        el.style.left = `${String(50 + Math.cos(rad) * ORBIT_RADIUS_PCT)}%`
        el.style.top = `${String(50 + Math.sin(rad) * ORBIT_RADIUS_PCT)}%`
      })
    }
    const step = () => {
      gsap.to(state, {
        angle: state.angle + 60,
        duration: 1.2,
        ease: "power3.inOut",
        onUpdate: () => {
          applyOrbit(state.angle)
        },
      })
    }
    const interval = window.setInterval(step, 2400)
    return () => {
      window.clearInterval(interval)
      gsap.killTweensOf(state)
    }
  }, [inViewOrbit, reducedMotion])

  // Scroll-drawn hairline grid lines & staggered card pop-in
  useEffect(() => {
    const grid = gridRef.current
    if (!grid) return
    const gsap = ensureGsap()
    const hLines = hLineRefs.current.filter((el): el is HTMLDivElement => el !== null)
    const vLines = vLineRefs.current.filter((el): el is HTMLDivElement => el !== null)
    const cards = cardRefs.current.filter((el): el is HTMLDivElement => el !== null)

    if (reducedMotion) {
      gsap.set(hLines, { scaleX: 1 })
      gsap.set(vLines, { scaleY: 1 })
      gsap.set(cards, { autoAlpha: 1, scale: 1, rotate: 0 })
      if (toolsCountRef.current) toolsCountRef.current.textContent = "6"
      if (toolsLabelRef.current) {
        toolsLabelRef.current.textContent = lang === "es" ? "herramientas" : "tools"
      }
      return
    }

    const ctx = gsap.context(() => {
      // Hairline horizontal & vertical draw
      hLines.forEach((line, idx) => {
        gsap.fromTo(
          line,
          { scaleX: 0 },
          {
            scaleX: 1,
            ease: "none",
            transformOrigin: "left center",
            scrollTrigger: {
              trigger: grid,
              start: `top ${String(92 - Math.min(idx * 4, 24))}%`,
              end: `top ${String(52 - Math.min(idx * 3, 20))}%`,
              scrub: true,
            },
          },
        )
      })
      vLines.forEach((line, idx) => {
        gsap.fromTo(
          line,
          { scaleY: 0 },
          {
            scaleY: 1,
            ease: "none",
            transformOrigin: "top center",
            scrollTrigger: {
              trigger: grid,
              start: `top ${String(90 - Math.abs(idx - 3) * 3)}%`,
              end: "bottom 65%",
              scrub: true,
            },
          },
        )
      })

      // Cards pop-in with live 0 -> 6 tool counter via DOM ref
      const countObj = { n: 0 }
      const tl = gsap.timeline({
        scrollTrigger: {
          trigger: grid,
          start: "top 80%",
          once: true,
        },
      })
      tl.fromTo(
        cards,
        { autoAlpha: 0, scale: 0.58, rotate: (i: number) => (i % 2 === 0 ? -5 : 5) },
        {
          autoAlpha: 1,
          scale: 1,
          rotate: 0,
          duration: 0.55,
          ease: "back.out(1.6)",
          stagger: 0.08,
        },
        0,
      ).fromTo(
        countObj,
        { n: 0 },
        {
          n: 6,
          duration: 0.75,
          ease: "power2.out",
          onUpdate: () => {
            const rounded = Math.round(countObj.n)
            if (toolsCountRef.current) {
              toolsCountRef.current.textContent = String(rounded)
            }
            if (toolsLabelRef.current) {
              toolsLabelRef.current.textContent =
                rounded === 1
                  ? lang === "es"
                    ? "herramienta"
                    : "tool"
                  : lang === "es"
                    ? "herramientas"
                    : "tools"
            }
          },
        },
        0.05,
      )
    }, grid)

    return () => {
      ctx.revert()
    }
  }, [lang, reducedMotion])

  // Badge, lime stem, and $total -> $0 countdown reveal via DOM ref (0 React re-renders)
  const offerRanRef = useRef(false)
  useEffect(() => {
    if (!inViewOffer || offerRanRef.current) return
    offerRanRef.current = true

    const badge = badgeRef.current
    const stem = stemRef.current
    const dot = stemDotRef.current
    const card = offerCardRef.current
    const costEl = offerCostRef.current
    if (!badge || !stem || !dot || !card || !costEl) return

    if (reducedMotion) {
      costEl.textContent = "$0"
      return
    }

    const gsap = ensureGsap()
    const counter = { val: liveTotal || 900 }
    costEl.textContent = `$${String(Math.round(counter.val))}`

    const tl = gsap.timeline()
    tl.fromTo(
      badge,
      { autoAlpha: 0, scale: 0.4, rotate: -24 },
      { autoAlpha: 1, scale: 1, rotate: 0, duration: 0.65, ease: "back.out(1.7)" },
      0,
    )
      .fromTo(
        stem,
        { scaleY: 0 },
        { scaleY: 1, duration: 0.4, ease: "power2.out", transformOrigin: "top center" },
        0.32,
      )
      .fromTo(
        dot,
        { scale: 0 },
        { scale: 1, duration: 0.32, ease: "back.out(2.5)" },
        0.62,
      )
      .fromTo(
        card,
        { autoAlpha: 0, scale: 0.75, rotate: 3 },
        { autoAlpha: 1, scale: 1, rotate: 0, duration: 0.65, ease: "back.out(1.6)" },
        0.7,
      )
      .to(
        counter,
        {
          val: 0,
          duration: 1.1,
          ease: "power2.inOut",
          onUpdate: () => {
            costEl.textContent = `$${String(Math.max(0, Math.round(counter.val)))}`
          },
        },
        0.9,
      )
  }, [inViewOffer, liveTotal, reducedMotion])

  const activeConnector = activeLinkKey
    ? CONNECTORS.find((c) => c.id === activeLinkKey) ?? null
    : null

  return (
    <section
      ref={sectionRef}
      id="why-mango"
      aria-label={t("Why Mango Harness", "Por qué Mango Harness")}
      className="relative z-[2] bg-[var(--color-grey)] pt-[clamp(72px,calc(var(--spacing)*120),128px)] pb-[clamp(56px,calc(var(--spacing)*80),96px)]"
    >
      {/* Header */}
      <div className="loopsii-container">
        <p className="loopsii-note text-[var(--color-coral)]">
          {t("the glue-code tax", "el impuesto del pegamento")}
        </p>
        <h2 className="loopsii-h2 mt-5 max-w-[clamp(520px,calc(var(--spacing)*880),900px)] text-balance text-black max-[1023px]:mt-3">
          {t(
            "Your agent workflow shouldn't take six glued-together tools",
            "Tu flujo con agentes no debería depender de seis herramientas sueltas",
          )}
        </h2>
      </div>

      {/* Swiss Hairline Architectural Grid (8-col desktop, 4-col tablet, 2-col mobile) */}
      <div
        ref={gridRef}
        className="relative mx-auto mt-[clamp(36px,calc(var(--spacing)*64),72px)] w-full max-w-[2560px]"
      >
        {/* Top 4x3 Fragmented-Tool Matrix + Summary Cells */}
        <div className="relative">
          {/* Scroll-drawn Horizontal Hairline Rules */}
          <div aria-hidden="true" className="pointer-events-none absolute inset-0 overflow-hidden">
            {[0, 33.33, 66.66, 100].map((pct, i) => (
              <div
                key={`h-${String(pct)}`}
                ref={(el) => {
                  hLineRefs.current[i] = el
                }}
                className="absolute inset-x-0 h-px bg-black/18"
                style={{ top: `${String(pct)}%` }}
              />
            ))}
          </div>

          {/* Scroll-drawn Vertical Hairline Rules */}
          <div aria-hidden="true" className="pointer-events-none absolute inset-0 hidden overflow-hidden lg:block">
            {[12.5, 25, 37.5, 50, 62.5, 75, 87.5].map((pct, i) => (
              <div
                key={`v-${String(pct)}`}
                ref={(el) => {
                  vLineRefs.current[i] = el
                }}
                className="absolute inset-y-0 w-px bg-black/18"
                style={{ left: `${String(pct)}%` }}
              />
            ))}
          </div>

          <div className="relative grid grid-cols-2 gap-px p-px sm:grid-cols-4 lg:grid-cols-8">
            {/* Coral Hover-Drawn SVG Bezier Connector Curves (desktop top-left 4x3 span) */}
            <div
              aria-hidden="true"
              className="pointer-events-none absolute left-0 top-0 z-20 hidden h-full w-1/2 lg:block"
            >
              <svg
                viewBox="0 0 400 300"
                className="size-full overflow-visible"
                fill="none"
              >
                {CONNECTORS.map((conn) => {
                  const isActive = activeLinkKey === conn.id
                  return (
                    <g key={conn.id}>
                      <path
                        d={conn.path}
                        stroke="#fa8e66"
                        strokeWidth={1.75}
                        strokeLinecap="round"
                        pathLength={1}
                        strokeDasharray={1}
                        strokeDashoffset={isActive ? 0 : 1}
                        style={{
                          opacity: isActive ? 1 : 0,
                          transition:
                            "stroke-dashoffset 0.55s cubic-bezier(0.65, 0, 0.35, 1), opacity 0.25s ease",
                        }}
                      />
                      <path
                        d={conn.arrow}
                        stroke="#fa8e66"
                        strokeWidth={1.75}
                        strokeLinecap="round"
                        strokeLinejoin="round"
                        style={{
                          opacity: isActive ? 1 : 0,
                          transition: isActive
                            ? "opacity 0.2s ease 0.42s"
                            : "opacity 0.15s ease",
                        }}
                      />
                    </g>
                  )
                })}
              </svg>

              {/* Editorial Geist Italic Note beside active Bezier curve */}
              {activeConnector ? (
                <div className="grid size-full grid-cols-4 grid-rows-3">
                  <div
                    className={cn(
                      "flex items-center justify-center p-4",
                      activeConnector.noteGridClass,
                    )}
                  >
                    <p className="loopsii-note text-center text-[var(--color-coral)]">
                      {lang === "es"
                        ? activeConnector.noteEs
                        : activeConnector.noteEn}
                    </p>
                  </div>
                </div>
              ) : null}
            </div>

            {/* 6 Checkerboard Fragmented-Tool Cards */}
            {FRAGMENTED_TOOLS.map((tool, idx) => {
              const poolIdx = (poolIndices[idx] ?? 0) % tool.pool.length
              const activeEntry = tool.pool[poolIdx] ?? tool.pool[0] ?? DEFAULT_TOOL_ENTRY
              const isHovered = hoveredCardId === tool.id
              return (
                <div
                  key={tool.id}
                  ref={(el) => {
                    cardRefs.current[idx] = el
                  }}
                  onMouseEnter={() => {
                    setHoveredCardId(tool.id)
                    if (tool.linkKey) setActiveLinkKey(tool.linkKey)
                  }}
                  onMouseLeave={() => {
                    setHoveredCardId(null)
                    setActiveLinkKey(null)
                  }}
                  onClick={() => {
                    if (tool.linkKey) {
                      setActiveLinkKey((prev) =>
                        prev === tool.linkKey ? null : (tool.linkKey ?? null),
                      )
                    }
                  }}
                  tabIndex={0}
                  onFocus={() => {
                    setHoveredCardId(tool.id)
                    if (tool.linkKey) setActiveLinkKey(tool.linkKey)
                  }}
                  onBlur={() => {
                    setHoveredCardId(null)
                    setActiveLinkKey(null)
                  }}
                  className={cn(
                    "group relative z-10 m-1.5 flex aspect-square cursor-pointer flex-col justify-between rounded-[20px] bg-white p-4 outline-none transition-shadow duration-300 focus-visible:ring-2 focus-visible:ring-[var(--color-coral)] lg:m-1.5 xl:p-5",
                    isHovered && "shadow-[0_14px_40px_rgba(0,0,0,0.09)]",
                    tool.gridClass,
                  )}
                >
                  {/* Top Row: Swatch + Animated Mango Fold Avatar Corner Badge */}
                  <div className="flex items-start justify-between gap-2">
                    <span
                      className="size-8 shrink-0 rounded-[10px] sm:size-9"
                      style={{ backgroundColor: tool.color }}
                    />
                    <span className="inline-flex size-9 shrink-0 items-center justify-center rounded-full bg-black/[0.04]">
                      <MangoFoldAvatar
                        shape={tool.shape}
                        color={tool.avatarColor}
                        eyes={tool.eyes}
                        hoverEyes={tool.hoverEyes}
                        size={32}
                        seed={`stack-${tool.id}`}
                        animated={inViewGrid && !reducedMotion}
                        interactive
                        trackPointer
                      />
                    </span>
                  </div>

                  {/* Middle: Slot-machine cycling tool name */}
                  <div className="my-auto py-1">
                    <div className="relative h-[1.45em] overflow-hidden text-[clamp(15px,1.25vw,20px)] font-semibold tracking-[-0.02em] text-black">
                      <AnimatePresence mode="wait" initial={false}>
                        <motion.span
                          key={`${tool.id}-${String(poolIdx)}-${lang}`}
                          initial={
                            reducedMotion ? undefined : { y: "105%", opacity: 0 }
                          }
                          animate={{ y: "0%", opacity: 1 }}
                          exit={
                            reducedMotion ? undefined : { y: "-105%", opacity: 0 }
                          }
                          transition={{ duration: 0.36, ease: [0.22, 1, 0.36, 1] }}
                          className="block truncate leading-[1.35]"
                        >
                          {lang === "es" ? activeEntry.es : activeEntry.en}
                        </motion.span>
                      </AnimatePresence>
                    </div>
                    <p className="mt-0.5 truncate text-[clamp(11.5px,0.92vw,14px)] text-black/55">
                      {lang === "es" ? tool.roleEs : tool.roleEn}
                    </p>
                  </div>

                  {/* Bottom: Annual cost / local shell note */}
                  <div className="flex items-baseline justify-between gap-2">
                    <span className="tabular-nums text-[clamp(19px,1.8vw,30px)] font-semibold tracking-[-0.03em] text-black">
                      {activeEntry.priceYr > 0
                        ? `$${String(activeEntry.priceYr)}`
                        : "$0"}
                      <span className="ml-0.5 text-[0.55em] font-medium text-black/45">
                        {activeEntry.priceYr > 0
                          ? t("/yr", "/año")
                          : t(" local", " local")}
                      </span>
                    </span>
                  </div>
                </div>
              )
            })}

            {/* Right Summary Cell 1: "6 tools" */}
            <div className="col-start-1 row-start-4 flex flex-col justify-center p-5 sm:col-start-1 sm:row-start-4 lg:col-start-6 lg:row-start-2 lg:p-6">
              <div className="flex items-baseline gap-0.5">
                <span
                  ref={toolsCountRef}
                  className="tabular-nums text-[clamp(42px,4.2vw,68px)] font-medium leading-none tracking-[-0.035em] text-black"
                >
                  6
                </span>
                <span className="text-[clamp(22px,2vw,30px)] font-semibold text-[var(--color-coral)]">
                  +
                </span>
              </div>
              <p
                ref={toolsLabelRef}
                className="mt-2 text-[clamp(14px,1.1vw,18px)] font-medium text-black/75"
              >
                {t("tools", "herramientas")}
              </p>
            </div>

            {/* Right Summary Cell 2: "0 shared memory" */}
            <div className="col-start-2 row-start-4 flex flex-col justify-center p-5 sm:col-start-3 sm:row-start-4 lg:col-start-8 lg:row-start-2 lg:p-6">
              <div className="flex items-baseline gap-1">
                <span className="tabular-nums text-[clamp(42px,4.2vw,68px)] font-medium leading-none tracking-[-0.035em] text-black">
                  0
                </span>
              </div>
              <p className="mt-2 text-[clamp(14px,1.1vw,18px)] font-medium text-black/75">
                {t("shared memory", "memoria compartida")}
              </p>
            </div>

            {/* Right Summary Cell 3: "you keep them in sync" + 3 corner registration squares */}
            <div className="relative col-span-2 row-start-5 flex flex-col justify-center p-5 sm:col-span-2 sm:col-start-2 sm:row-start-4 lg:col-span-2 lg:col-start-6 lg:row-start-3 lg:p-6">
              <span
                aria-hidden="true"
                className="pointer-events-none absolute left-0 top-0 -ml-1 -mt-1 hidden size-2 bg-black lg:block"
              />
              <span
                aria-hidden="true"
                className="pointer-events-none absolute bottom-0 left-0 -mb-1 -ml-1 hidden size-2 bg-black lg:block"
              />
              <span
                aria-hidden="true"
                className="pointer-events-none absolute right-0 top-0 -mr-1 -mt-1 hidden size-2 bg-black lg:block"
              />
              <p className="text-[clamp(22px,2vw,34px)] font-medium leading-[1.12] tracking-[-0.025em] text-black">
                {t("you keep them in sync", "tú las mantienes al día")}
              </p>
              <p className="mt-2 font-mono text-[11.5px] uppercase tracking-[0.06em] text-black/50">
                {t(
                  `~ $${String(liveTotal)}/yr est. glue stack · hover cards`,
                  `~ $${String(liveTotal)}/año est. · pasa el cursor`,
                )}
              </p>
            </div>
          </div>
        </div>

        {/* Sticky-Sided Orbiting Hub Ring */}
        <div
          ref={orbitWrapRef}
          className="relative border-t border-black/18 py-[clamp(64px,9vw,132px)]"
        >
          {/* Center hairline vertical spine passing behind hub */}
          <div
            aria-hidden="true"
            className="pointer-events-none absolute inset-y-0 left-1/2 hidden w-px -translate-x-1/2 bg-black/15 lg:block"
          />

          <div className="loopsii-container grid grid-cols-1 items-center gap-12 lg:grid-cols-[1fr_auto_1fr] lg:gap-8">
            {/* Left Sticky Copy */}
            <div className="text-center lg:self-stretch lg:text-right">
              <p className="text-[clamp(26px,2.8vw,46px)] font-medium leading-[1.1] tracking-[-0.028em] text-black lg:sticky lg:top-[calc(50lvh-1.1em)]">
                {t("One thin", "Un daemon")}
                <br />
                {t("Rust daemon", "ligero en Rust")}
              </p>
            </div>

            {/* Center Orbiting Ring (478px scaled cleanly) */}
            <div
              ref={orbitRingRef}
              className="relative mx-auto flex aspect-square w-[clamp(290px,34vw,478px)] items-center justify-center"
            >
              {/* Soft acid-lime ambient glow behind center hub */}
              <div
                aria-hidden="true"
                className="pointer-events-none absolute size-[62%] rounded-full bg-[var(--color-main)]/45 blur-[42px]"
              />

              {/* Dashed outer ring rotating smoothly */}
              <svg
                ref={orbitSvgRef}
                viewBox="0 0 478 478"
                aria-hidden="true"
                className="pointer-events-none absolute inset-0 size-full will-change-transform"
                style={{
                  transform: "rotate(0deg) translateZ(0)",
                }}
              >
                <circle
                  cx="239"
                  cy="239"
                  r="210"
                  fill="none"
                  stroke="#000000"
                  strokeOpacity="0.4"
                  strokeWidth="1.75"
                  pathLength={140}
                  strokeDasharray="1 1"
                />
              </svg>

              {/* Central Animated Chief Mango Fold Avatar */}
              <div className="relative z-10 flex flex-col items-center gap-2.5">
                <div className="inline-flex size-[clamp(96px,9vw,128px)] items-center justify-center rounded-full border border-black/10 bg-white shadow-[0_22px_50px_-20px_rgba(0,0,0,0.22)]">
                  <MangoFoldAvatar
                    shape="pocket"
                    color="#f8c48d"
                    eyes="happy"
                    hoverEyes="excited"
                    size={96}
                    seed="orbit-chief"
                    animated={inViewOrbit && !reducedMotion}
                    interactive
                    trackPointer
                  />
                </div>
                <span className="rounded-full bg-black px-4 py-1.5 text-[13px] font-semibold tracking-[-0.01em] text-white shadow-md">
                  {t("Your repo", "Tu repo")}
                </span>
              </div>

              {/* 6 Floating Capability Pills (mathematically counter-rotated upright!) */}
              {ORBIT_PILLS.map((pill, i) => {
                const rad = (pill.angleDeg * Math.PI) / 180
                const leftPct = 50 + Math.cos(rad) * ORBIT_RADIUS_PCT
                const topPct = 50 + Math.sin(rad) * ORBIT_RADIUS_PCT
                return (
                  <span
                    key={pill.id}
                    ref={(el) => {
                      orbitPillRefs.current[i] = el
                    }}
                    className="absolute z-20 -translate-x-1/2 -translate-y-1/2 whitespace-nowrap rounded-full border border-black/10 bg-white px-3.5 py-2 text-[clamp(11.5px,0.95vw,15px)] font-semibold tracking-[-0.015em] text-black shadow-[0_10px_28px_-10px_rgba(0,0,0,0.18)] will-change-transform sm:px-4 sm:py-2.5"
                    style={{
                      left: `${String(leftPct)}%`,
                      top: `${String(topPct)}%`,
                    }}
                  >
                    {lang === "es" ? pill.es : pill.en}
                  </span>
                )
              })}
            </div>

            {/* Right Sticky Copy */}
            <div className="text-center lg:self-stretch lg:text-left">
              <p className="text-[clamp(26px,2.8vw,46px)] font-medium leading-[1.1] tracking-[-0.028em] text-black lg:sticky lg:top-[calc(50lvh-1.1em)]">
                {t("Every device", "Todos tus equipos")}
                <br />
                {t("in sync", "en sintonía")}
              </p>
            </div>
          </div>
        </div>

        {/* Lime Drop Connector Stem -> $0 / self-hosted Card */}
        <div
          ref={offerRef}
          className="relative flex flex-col items-center pb-12 pt-4"
        >
          {/* Vibrant Lime Badge */}
          <div
            ref={badgeRef}
            className="relative z-10 inline-flex size-[88px] items-center justify-center rounded-[24px] bg-[var(--color-main)] shadow-[0_18px_40px_-14px_rgba(0,0,0,0.18)]"
          >
            <MangoFoldAvatar
              shape="pocket"
              color="#18181b"
              eyes="excited"
              hoverEyes="wink"
              size={64}
              seed="offer-badge"
              animated={inViewOffer && !reducedMotion}
              interactive
              trackPointer
            />
          </div>

          {/* Crisp Vertical Black Connector Stem + Square Dot */}
          <div
            ref={stemRef}
            aria-hidden="true"
            className="h-16 w-px bg-black"
          />
          <div
            ref={stemDotRef}
            aria-hidden="true"
            className="-mt-1 size-2 bg-black"
          />

          {/* Summary $0 / self-hosted Card */}
          <div
            ref={offerCardRef}
            className="mt-0 w-full max-w-[460px] rounded-[24px] border border-black/8 bg-white px-8 py-9 text-center shadow-[0_24px_64px_-24px_rgba(0,0,0,0.16)]"
          >
            <p className="text-[clamp(24px,2vw,32px)] font-semibold tracking-[-0.025em] text-black">
              Mango Harness
            </p>
            <p className="mt-1 text-[16px] font-medium text-black/60">
              {t(
                "All six workflows in one local daemon",
                "Los seis flujos en un solo daemon local",
              )}
            </p>
            <div className="mt-5 flex items-baseline justify-center gap-1.5">
              <span
                ref={offerCostRef}
                className="tabular-nums text-[clamp(56px,5.2vw,80px)] font-medium leading-none tracking-[-0.04em] text-black"
              >
                $0
              </span>
              <span className="text-[19px] font-medium text-black/55">
                {t("/ self-hosted", "/ local")}
              </span>
            </div>
            <p className="mt-4 font-mono text-[11px] uppercase tracking-[0.06em] text-black/48">
              {t(
                "Bring your own provider subscriptions · Open source",
                "Usa tus propias suscripciones de proveedor · Código abierto",
              )}
            </p>
          </div>
        </div>
      </div>

      {/* Bottom Vibrant Acid-Lime (#c4f041) CTA Banner */}
      <div ref={bannerRef} className="loopsii-container mt-6">
        <div className="flex flex-col items-start gap-10 rounded-[36px] bg-[var(--color-main)] px-7 py-10 shadow-[0_4px_90px_rgba(0,0,0,0.05)] sm:rounded-[48px] sm:p-12 lg:flex-row lg:items-center lg:gap-16 lg:rounded-[60px] lg:px-[clamp(48px,4.5vw,84px)] lg:py-[clamp(48px,4vw,76px)]">
          {/* Left Column: Headline + Animated Avatar Cluster */}
          <div className="flex w-full flex-col gap-6 lg:w-[46%] lg:shrink-0">
            <h3 className="loopsii-h3 max-w-[580px] text-balance text-black">
              {t(
                "Move your whole agent team into one local daemon.",
                "Muda todo tu equipo de agentes a un solo daemon local.",
              )}
            </h3>
            <div className="flex items-center -space-x-2.5">
              {BANNER_AVATARS.map((av) => (
                <span
                  key={av.id}
                  className="inline-flex size-12 items-center justify-center rounded-full border-2 border-[var(--color-main)] bg-black/8 shadow-sm transition-transform hover:-translate-y-1 hover:z-10 sm:size-14"
                >
                  <MangoFoldAvatar
                    shape={av.shape}
                    color={av.color}
                    eyes={av.eyes}
                    hoverEyes={av.hoverEyes}
                    size={42}
                    seed={`banner-${av.id}`}
                    animated={inViewBanner && !reducedMotion}
                    interactive
                    trackPointer
                  />
                </span>
              ))}
              <span className="pl-5 font-mono text-[11px] font-medium uppercase tracking-[0.06em] text-black/65">
                {t("macOS · Linux · iPhone", "macOS · Linux · iPhone")}
              </span>
            </div>
          </div>

          {/* Right Column: Copy + Prominent Working Download & TestFlight Links */}
          <div className="flex flex-1 flex-col items-start gap-6">
            <p className="max-w-[620px] text-[clamp(16px,1.2vw,20px)] font-medium leading-[1.45] tracking-[-0.015em] text-black/85">
              {t(
                "Native macOS arm64 desktop app, thin Linux daemon, and SwiftUI iPhone companion synced over Tailscale. Zero cloud relay, zero lock-in — your repos and provider credentials stay on your machine.",
                "App nativa para macOS arm64, daemon ligero en Linux y app de iPhone en SwiftUI sincronizados por Tailscale. Sin relays en la nube ni ataduras: tus repos y claves de proveedor se quedan en tu equipo.",
              )}
            </p>

            <div className="flex flex-wrap items-center gap-3">
              <LoopsiiButton
                href={RELEASES_URL}
                external
                variant="onLime"
                size="lg"
              >
                {t("Download Latest Release", "Descargar última versión")}
              </LoopsiiButton>

              <a
                href={TESTFLIGHT_URL}
                target="_blank"
                rel="noreferrer noopener"
                className="inline-flex min-h-[54px] items-center justify-center gap-2 whitespace-nowrap rounded-full border border-black/20 bg-white/80 px-6 py-3 text-[15px] font-medium text-black backdrop-blur-sm transition-colors hover:border-black/45 hover:bg-white"
              >
                <AppleIcon className="size-4 shrink-0" />
                <span>{t("iPhone TestFlight", "TestFlight iPhone")}</span>
              </a>

              <a
                href={GITHUB_URL}
                target="_blank"
                rel="noreferrer noopener"
                className="inline-flex min-h-[54px] items-center justify-center gap-2 whitespace-nowrap rounded-full px-4 py-3 text-[14.5px] font-medium text-black/75 transition-colors hover:text-black"
              >
                <GitHubMark className="size-4 shrink-0" />
                <span>GitHub</span>
              </a>
            </div>
          </div>
        </div>
      </div>
    </section>
  )
}
