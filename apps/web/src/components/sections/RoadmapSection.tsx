import { useCallback, useEffect, useRef, useState, type CSSProperties } from "react"
import { MangoFoldAvatar, type FoldEyesId, type FoldShapeId } from "@/components/avatars"
import { ALL_RELEASES_URL } from "@/data/links"
import { useLang } from "@/i18n/lang"
import { ensureGsap, ScrollTrigger, useInView, usePrefersReducedMotion } from "@/lib/motion"

interface Milestone {
  readonly index: string
  readonly digit: number
  readonly version: string
  readonly accent: string
  readonly titleEn: string
  readonly titleEs: string
  readonly badgeEn: string
  readonly badgeEs: string
  readonly avatarShape: FoldShapeId
  readonly avatarEyes: FoldEyesId
  readonly avatarHoverEyes: FoldEyesId
  readonly avatarColor: string
  readonly bullets: readonly { readonly en: string; readonly es: string }[]
}

const MILESTONES: readonly Milestone[] = [
  {
    index: "01",
    digit: 1,
    version: "v0.1.0",
    accent: "#9ec3d5",
    titleEn: "Persistent Bots & Groups",
    titleEs: "Bots persistentes y grupos",
    badgeEn: "Shipped",
    badgeEs: "Publicado",
    avatarShape: "pocket",
    avatarEyes: "happy",
    avatarHoverEyes: "excited",
    avatarColor: "#f8c48d",
    bullets: [
      {
        en: "Always-on bots with dedicated memory & per-bot setup overrides",
        es: "Bots activos con memoria propia y ajustes independientes",
      },
      {
        en: "Supervised bot groups with @mentions and a unified composer",
        es: "Grupos supervisados con @menciones y compositor unificado",
      },
      {
        en: "Multi-day monthly, weekly, daily & interval recurring schedules",
        es: "Horarios recurrentes por intervalo, diario, semanal y mensual",
      },
    ],
  },
  {
    index: "02",
    digit: 2,
    version: "v0.1.1",
    accent: "#f3bd77",
    titleEn: "Grouped Tool Calls & Floating Drawer",
    titleEs: "Llamadas agrupadas y panel flotante",
    badgeEn: "Shipped",
    badgeEs: "Publicado",
    avatarShape: "diamond",
    avatarEyes: "focused",
    avatarHoverEyes: "wink",
    avatarColor: "#b494f0",
    bullets: [
      {
        en: "Consecutive tool calls & thinking grouped cleanly inside deployed agents",
        es: "Llamadas a herramientas y pensamiento agrupados en agentes desplegados",
      },
      {
        en: "24px rounded floating deployed-agent drawer across desktop & iOS",
        es: "Panel flotante de 24px para agentes desplegados en escritorio e iOS",
      },
      {
        en: "Live Running / Completed avatar stack & zero-jitter virtual lists",
        es: "Avatares en vivo de activos/completados y listas virtuales estables",
      },
    ],
  },
  {
    index: "03",
    digit: 3,
    version: "v0.1.2",
    accent: "#aac2aa",
    titleEn: "Codex Provider & 30× Lower Idle CPU",
    titleEs: "Proveedor Codex y 30× menos CPU",
    badgeEn: "Shipped",
    badgeEs: "Publicado",
    avatarShape: "escudo",
    avatarEyes: "curious",
    avatarHoverEyes: "happy",
    avatarColor: "#18181b",
    bullets: [
      {
        en: "OpenAI Codex provider with bracketed effort models & read-only isolation",
        es: "Proveedor OpenAI Codex con modelos de esfuerzo y aislamiento solo lectura",
      },
      {
        en: "Keyed animation wake grid cutting idle desktop CPU by up to 31×",
        es: "Temporizador unificado que reduce el CPU en reposo hasta 31×",
      },
      {
        en: "Auto-sorting bots by activity & clear provider unavailability reasons",
        es: "Orden automático por actividad y motivos claros por proveedor",
      },
    ],
  },
  {
    index: "04",
    digit: 4,
    version: "v0.1.3",
    accent: "#fa8e66",
    titleEn: "Zero Cloned Replies & Lockstep Bundles",
    titleEs: "Cero duplicados y paquetes sincronizados",
    badgeEn: "Latest",
    badgeEs: "Última",
    avatarShape: "star",
    avatarEyes: "excited",
    avatarHoverEyes: "happy",
    avatarColor: "#91dcf2",
    bullets: [
      {
        en: "Exact streamed message ID tracking eliminating duplicate replies",
        es: "Seguimiento exacto por ID eliminando respuestas duplicadas",
      },
      {
        en: "Signed macOS .dmg, Linux archive & iOS TestFlight shipped together",
        es: "DMG macOS firmado, paquete Linux y TestFlight iOS publicados juntos",
      },
      {
        en: "1,525+ verified Rust, desktop & SwiftUI tests passing on release gate",
        es: "1,525+ pruebas de Rust, escritorio y SwiftUI verificadas en lanzamiento",
      },
    ],
  },
]

const STEP_DEG = 40
const RING_SIZE = 2400
const RING_RADIUS = 1180
const RING_CENTER = RING_SIZE / 2
const ARC_PER_DEG = (2 * Math.PI * RING_RADIUS) / 360

function MilestoneCardBody({
  milestone,
  roll,
  isStatic,
}: {
  readonly milestone: Milestone
  readonly roll?: number
  readonly isStatic?: boolean
}) {
  const { t } = useLang()
  const clampedRoll = Math.max(-1, Math.min(1, roll ?? 0))

  return (
    <article className="flex w-full flex-col overflow-hidden rounded-[24px] border border-black/10 bg-white shadow-[0_20px_54px_-24px_rgba(0,0,0,0.2)]">
      {/* Colored header */}
      <div
        className="relative flex h-[200px] flex-col justify-between overflow-hidden p-6 sm:h-[228px] sm:p-7"
        style={{ backgroundColor: milestone.accent }}
      >
        {/* Giant vertical CSS odometer numeral */}
        <div
          aria-hidden="true"
          className="pointer-events-none absolute -bottom-7 left-3 flex select-none overflow-hidden text-[152px] font-semibold leading-[0.82] tracking-[-0.06em] text-black/[0.14] tabular-nums sm:text-[184px]"
        >
          <span className="inline-block">0</span>
          <span className="relative inline-flex h-[0.82em] flex-col overflow-hidden">
            <span
              className="flex flex-col will-change-transform"
              style={
                isStatic
                  ? undefined
                  : {
                      transform: `translate3d(0, calc(var(--roll, ${String(clampedRoll)}) * -0.82em), 0)`,
                    }
              }
            >
              <span className="block h-[0.82em]">{String(milestone.digit - 1)}</span>
              <span className="block h-[0.82em]">{String(milestone.digit)}</span>
              <span className="block h-[0.82em]">{String(milestone.digit + 1)}</span>
            </span>
          </span>
        </div>

        {/* Top row: version + badge */}
        <div className="relative z-[1] flex items-center justify-between gap-3">
          <span className="loopsii-label rounded-full bg-black/10 px-3 py-1.5 text-black">
            {milestone.version}
          </span>
          <span className="loopsii-note rounded-full bg-white px-3.5 py-1 text-[14px] text-black sm:text-[15px]">
            {t(milestone.badgeEn, milestone.badgeEs)}
          </span>
        </div>

        {/* Living avatar */}
        <div className="relative z-[1] flex items-end justify-end">
          <MangoFoldAvatar
            shape={milestone.avatarShape}
            eyes={milestone.avatarEyes}
            hoverEyes={milestone.avatarHoverEyes}
            color={milestone.avatarColor}
            size={70}
            seed={`roadmap-${milestone.version}`}
            interactive
            ariaLabel={t(
              `${milestone.titleEn} avatar`,
              `Avatar de ${milestone.titleEs}`,
            )}
          />
        </div>
      </div>

      {/* Crisp white body */}
      <div className="flex flex-1 flex-col justify-between gap-5 bg-white p-6 sm:p-7">
        <div>
          <h3 className="text-[21px] font-semibold leading-[1.15] tracking-[-0.025em] text-black sm:text-[25px]">
            {t(milestone.titleEn, milestone.titleEs)}
          </h3>
          <ul className="mt-4 flex flex-col divide-y divide-black/12">
            {milestone.bullets.map((bullet) => (
              <li
                key={bullet.en}
                className="flex items-start gap-3 py-2.5 first:pt-0 last:pb-0 sm:py-3"
              >
                <span
                  aria-hidden="true"
                  className="mt-[0.55em] size-[6px] shrink-0 bg-black"
                />
                <span className="text-[13.5px] leading-[1.45] text-black/80 sm:text-[14.5px]">
                  {t(bullet.en, bullet.es)}
                </span>
              </li>
            ))}
          </ul>
        </div>

        <div className="flex items-center justify-between pt-1">
          <span className="loopsii-label text-black/45">
            {milestone.index} / 04
          </span>
          <a
            href={ALL_RELEASES_URL}
            target="_blank"
            rel="noopener noreferrer"
            className="text-[13px] font-medium text-black/70 underline decoration-black/25 underline-offset-4 transition-colors hover:text-black hover:decoration-black"
          >
            {t("Release notes", "Notas de versión")}
          </a>
        </div>
      </div>
    </article>
  )
}

export function RoadmapSection() {
  const { t } = useLang()
  const reduced = usePrefersReducedMotion()
  const sectionRef = useRef<HTMLElement>(null)
  const wheelRef = useRef<HTMLDivElement>(null)
  const ringBaseRef = useRef<SVGCircleElement>(null)
  const ringGlowRef = useRef<SVGCircleElement>(null)
  const cardRefs = useRef<(HTMLDivElement | null)[]>([])
  const triggerRef = useRef<{ start: number; end: number } | null>(null)
  const inView = useInView(sectionRef, "200px 0px")
  const [activeIdx, setActiveIdx] = useState(0)

  const activeMilestone = MILESTONES[activeIdx] ?? MILESTONES[0]

  useEffect(() => {
    if (reduced) return
    const section = sectionRef.current
    const wheel = wheelRef.current
    if (!section || !wheel) return

    const gsap = ensureGsap()
    const totalSteps = MILESTONES.length - 1
    const maxDeg = -STEP_DEG * totalSteps

    const applyProgress = (progress: number) => {
      const clamped = Math.max(0, Math.min(1, progress))
      const wheelDeg = clamped * maxDeg
      wheel.style.transform = `translate3d(-50%, 0, 0) rotate(${wheelDeg.toFixed(3)}deg)`

      const dashOffset = (-wheelDeg * ARC_PER_DEG).toFixed(2)
      ringBaseRef.current?.setAttribute("stroke-dashoffset", dashOffset)
      ringGlowRef.current?.setAttribute("stroke-dashoffset", String(Number(dashOffset) + 1))

      cardRefs.current.forEach((node, idx) => {
        if (!node) return
        const roll = Math.max(-1, Math.min(1, idx + wheelDeg / STEP_DEG))
        node.style.setProperty("--roll", roll.toFixed(4))
      })

      const nextIdx = Math.round(clamped * totalSteps)
      setActiveIdx((prev) => (prev === nextIdx ? prev : nextIdx))
    }

    applyProgress(0)

    const st = ScrollTrigger.create({
      trigger: section,
      start: "top top",
      end: "bottom bottom",
      scrub: true,
      onUpdate: (self) => {
        applyProgress(self.progress)
      },
      onRefresh: (self) => {
        triggerRef.current = { start: self.start, end: self.end }
      },
    })
    triggerRef.current = { start: st.start, end: st.end }

    const ctx = gsap.context(() => {}, section)
    return () => {
      triggerRef.current = null
      st.kill()
      ctx.revert()
    }
  }, [reduced])

  const scrollToMilestone = useCallback((idx: number) => {
    const st = triggerRef.current
    if (!st) return
    const progress = idx / (MILESTONES.length - 1)
    const targetY = st.start + (st.end - st.start) * progress
    window.scrollTo({ top: targetY, behavior: "smooth" })
  }, [])

  if (reduced) {
    return (
      <section className="loopsii-grid-band relative z-[2] py-[calc(var(--spacing)*100)] max-[479px]:py-[calc(var(--spacing)*80)]">
        <div className="loopsii-container mx-auto max-w-[2560px]">
          <div className="mx-auto max-w-[820px] text-center">
            <p className="loopsii-note text-black/70">
              {t("What's shipping", "Qué estamos lanzando")}
            </p>
            <h2 className="loopsii-h2 mt-2 text-balance text-black">
              {t(
                "Built fast, shipped in lockstep.",
                "Construido rápido, actualizado en bloque.",
              )}
            </h2>
          </div>

          <div className="mx-auto mt-12 grid max-w-[1040px] grid-cols-1 gap-5 md:grid-cols-2">
            {MILESTONES.map((m) => (
              <MilestoneCardBody key={m.version} milestone={m} isStatic />
            ))}
          </div>
        </div>
      </section>
    )
  }

  return (
    <section
      ref={sectionRef}
      className="loopsii-grid-band relative z-[2] h-[360lvh] max-[1023px]:h-[260lvh]"
    >
      <div className="sticky top-0 flex h-[100lvh] flex-col overflow-clip pt-[calc(var(--nav-space)+16px)]">
        {/* Top centered intro */}
        <div className="loopsii-container mx-auto shrink-0 text-center">
          <p className="loopsii-note text-black/70">
            {t("What's shipping", "Qué estamos lanzando")}
          </p>
          <h2 className="loopsii-h2 mx-auto mt-1.5 max-w-[860px] text-balance text-black">
            {t(
              "Built fast, shipped in lockstep.",
              "Construido rápido, actualizado en bloque.",
            )}
          </h2>
        </div>

        {/* Orbital dial & tilted card wheel */}
        <div
          className="relative mt-6 min-h-0 flex-1 sm:mt-8"
          style={
            {
              "--pivot": "1260px",
              "--card-w": "min(460px, 84vw)",
            } as CSSProperties
          }
        >
          {/* Massive dashed orbital SVG ring behind cards */}
          <svg
            aria-hidden="true"
            viewBox={`0 0 ${String(RING_SIZE)} ${String(RING_SIZE)}`}
            className="pointer-events-none absolute top-[120px] left-1/2 h-[2400px] w-[2400px] -translate-x-1/2 max-[1023px]:top-[70px] max-[1023px]:h-[1560px] max-[1023px]:w-[1560px]"
          >
            <defs>
              <linearGradient
                id="mh-roadmap-glow-mask"
                x1="0%"
                y1="0%"
                x2="100%"
                y2="0%"
              >
                <stop offset="28%" stopColor="#fff" stopOpacity="0" />
                <stop offset="44%" stopColor="#fff" stopOpacity="1" />
                <stop offset="56%" stopColor="#fff" stopOpacity="1" />
                <stop offset="72%" stopColor="#fff" stopOpacity="0" />
              </linearGradient>
              <mask id="mh-roadmap-arc-mask">
                <rect
                  x="0"
                  y="0"
                  width={RING_SIZE}
                  height={RING_SIZE}
                  fill="url(#mh-roadmap-glow-mask)"
                />
              </mask>
            </defs>

            <circle
              ref={ringBaseRef}
              cx={RING_CENTER}
              cy={RING_CENTER}
              r={RING_RADIUS}
              fill="none"
              stroke="rgba(0,0,0,0.2)"
              strokeWidth="1.5"
              strokeDasharray="2 12"
            />

            <circle
              ref={ringGlowRef}
              cx={RING_CENTER}
              cy={RING_CENTER}
              r={RING_RADIUS}
              fill="none"
              stroke={activeMilestone?.accent ?? "#9ec3d5"}
              strokeWidth="20"
              strokeDasharray="3 11"
              strokeOpacity={inView ? 0.85 : 0}
              mask="url(#mh-roadmap-arc-mask)"
              style={{
                transition: "stroke 0.45s ease-out, stroke-opacity 0.4s ease-out",
              }}
            />
          </svg>

          {/* Distant lower-pivot rotating wheel */}
          <div
            ref={wheelRef}
            className="absolute top-[16px] left-1/2 grid w-[min(460px,84vw)] will-change-transform max-[1023px]:top-[10px] max-[1023px]:[transform-origin:50%_800px] lg:[transform-origin:50%_1300px]"
            style={{
              transform: "translate3d(-50%, 0, 0) rotate(0deg)",
            }}
          >
            {MILESTONES.map((m, idx) => (
              <div
                key={m.version}
                ref={(el) => {
                  cardRefs.current[idx] = el
                }}
                className="col-start-1 row-start-1 will-change-transform max-[1023px]:[transform-origin:50%_800px] lg:[transform-origin:50%_1300px]"
                style={
                  {
                    transform: `rotate(${String(idx * STEP_DEG)}deg)`,
                    "--roll": idx === 0 ? "0" : "1",
                  } as CSSProperties
                }
              >
                <MilestoneCardBody milestone={m} roll={idx === 0 ? 0 : 1} />
              </div>
            ))}
          </div>

          {/* Minimal jump indicator pill */}
          <div className="pointer-events-auto absolute bottom-5 left-1/2 z-10 flex -translate-x-1/2 items-center gap-2 rounded-full border border-black/15 bg-white/85 px-3 py-1.5 backdrop-blur-md">
            {MILESTONES.map((m, idx) => {
              const active = idx === activeIdx
              return (
                <button
                  key={m.version}
                  type="button"
                  onClick={() => {
                    scrollToMilestone(idx)
                  }}
                  aria-label={t(
                    `Jump to ${m.version} ${m.titleEn}`,
                    `Ir a ${m.version} ${m.titleEs}`,
                  )}
                  aria-current={active ? "step" : undefined}
                  className="flex cursor-pointer items-center gap-1.5 rounded-full px-2 py-1 text-[12px] font-medium transition-colors hover:bg-black/5"
                >
                  <span
                    aria-hidden="true"
                    className="size-2 rounded-full transition-transform duration-300"
                    style={{
                      backgroundColor: active ? m.accent : "rgba(0,0,0,0.2)",
                      transform: active ? "scale(1.25)" : "scale(1)",
                    }}
                  />
                  <span
                    className={`font-mono text-[11px] tabular-nums ${
                      active ? "text-black" : "text-black/45 max-[479px]:hidden"
                    }`}
                  >
                    {m.index}
                  </span>
                </button>
              )
            })}
          </div>
        </div>
      </div>
    </section>
  )
}
