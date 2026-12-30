import { useEffect, useRef, type CSSProperties } from "react"
import { MangoFoldAvatar, type FoldEyesId, type FoldShapeId } from "@/components/avatars"
import { useLang } from "@/i18n/lang"
import { ensureGsap, gsap, ScrollTrigger, useInView, usePrefersReducedMotion } from "@/lib/motion"

interface OrbitAvatarSpec {
  readonly id: string
  readonly shape: FoldShapeId
  readonly color: string
  readonly tileBg: string
  readonly eyes: FoldEyesId
  readonly hoverEyes: FoldEyesId
  readonly angleDeg: number
  readonly sizeU: number
  readonly rounded: string
  readonly labelEn: string
  readonly labelEs: string
  readonly seed: number
}

const ORBIT_DIAMETER_U = 390
const ORBIT_RADIUS_U = 195
const CHIEF_SIZE_U = 198

// 8 orbiting animated Fold avatars placed around Loopsii's 390u circular orbit (r = 195u)
const ORBIT_ITEMS: readonly OrbitAvatarSpec[] = [
  {
    id: "chief",
    shape: "pocket",
    color: "#8fb3f5",
    tileBg: "#ffffff",
    eyes: "happy",
    hoverEyes: "excited",
    angleDeg: -82.6,
    sizeU: 110,
    rounded: "9999px",
    labelEn: "Chief",
    labelEs: "Chief",
    seed: 101,
  },
  {
    id: "agents",
    shape: "petal",
    color: "#d4ed95",
    tileBg: "#ffffff",
    eyes: "curious",
    hoverEyes: "happy",
    angleDeg: -38.8,
    sizeU: 116,
    rounded: "9999px",
    labelEn: "Agents",
    labelEs: "Agentes",
    seed: 102,
  },
  {
    id: "bots",
    shape: "flower",
    color: "#f094d0",
    tileBg: "#ffffff",
    eyes: "wink",
    hoverEyes: "excited",
    angleDeg: 2.6,
    sizeU: 100,
    rounded: "28%",
    labelEn: "Bots",
    labelEs: "Bots",
    seed: 103,
  },
  {
    id: "journeys",
    shape: "star",
    color: "#91dcf2",
    tileBg: "#ffffff",
    eyes: "focused",
    hoverEyes: "happy",
    angleDeg: 43.5,
    sizeU: 100,
    rounded: "28%",
    labelEn: "Journeys",
    labelEs: "Journeys",
    seed: 104,
  },
  {
    id: "watchers",
    shape: "heart",
    color: "#a2e2bc",
    tileBg: "#ffffff",
    eyes: "calm",
    hoverEyes: "happy",
    angleDeg: 86.5,
    sizeU: 106,
    rounded: "28%",
    labelEn: "Watchers",
    labelEs: "Watchers",
    seed: 105,
  },
  {
    id: "connectors",
    shape: "cloud",
    color: "#b494f0",
    tileBg: "#ffffff",
    eyes: "thinking",
    hoverEyes: "curious",
    angleDeg: 133.0,
    sizeU: 116,
    rounded: "9999px",
    labelEn: "Connectors",
    labelEs: "Conectores",
    seed: 106,
  },
  {
    id: "browser",
    shape: "diamond",
    color: "#f97316",
    tileBg: "#ffffff",
    eyes: "excited",
    hoverEyes: "wink",
    angleDeg: -177.1,
    sizeU: 100,
    rounded: "28%",
    labelEn: "Browser",
    labelEs: "Navegador",
    seed: 107,
  },
  {
    id: "iphone",
    shape: "escudo",
    color: "#f29191",
    tileBg: "#ffffff",
    eyes: "neutral",
    hoverEyes: "curious",
    angleDeg: -127.8,
    sizeU: 100,
    rounded: "28%",
    labelEn: "iPhone",
    labelEs: "iPhone",
    seed: 108,
  },
]

export function IntroOrbitSection() {
  const { lang, t } = useLang()
  const sectionRef = useRef<HTMLElement | null>(null)
  const centerWrapRef = useRef<HTMLDivElement | null>(null)
  const scrollRingRef = useRef<HTMLDivElement | null>(null)
  const driftRingRef = useRef<HTMLDivElement | null>(null)
  const overlayRef = useRef<HTMLDivElement | null>(null)
  const darkFadeRef = useRef<HTMLDivElement | null>(null)

  const scrollCounterRefs = useRef<(HTMLDivElement | null)[]>([])
  const driftCounterRefs = useRef<(HTMLDivElement | null)[]>([])
  const driftTlRef = useRef<gsap.core.Timeline | null>(null)

  const inView = useInView(sectionRef, "160px 0px")
  const inViewRef = useRef(inView)
  const reducedMotion = usePrefersReducedMotion()

  useEffect(() => {
    inViewRef.current = inView
  }, [inView])

  // Scroll-scrubbed orbit rotation (0 -> 120deg with upright counter-rotation),
  // center Chief breathing pulse, and bottom transition overlay into dark Distraction frame.
  useEffect(() => {
    const section = sectionRef.current
    const scrollRing = scrollRingRef.current
    const centerWrap = centerWrapRef.current
    const overlay = overlayRef.current
    const darkFade = darkFadeRef.current
    if (!section || !scrollRing || !centerWrap) return

    ensureGsap()

    if (reducedMotion) {
      gsap.set(scrollRing, { rotation: 0 })
      gsap.set(centerWrap, { scale: 1 })
      if (overlay) overlay.style.setProperty("--progress", "0")
      if (darkFade) gsap.set(darkFade, { opacity: 0 })
      return
    }

    const ctx = gsap.context(() => {
      const counters = scrollCounterRefs.current.filter(
        (el): el is HTMLDivElement => el !== null,
      )

      const orbitTl = gsap.timeline({
        scrollTrigger: {
          trigger: section,
          start: "top top",
          end: "bottom bottom",
          scrub: 0.6,
          invalidateOnRefresh: true,
        },
      })

      orbitTl.fromTo(scrollRing, { rotation: 0 }, { rotation: 120, ease: "none" }, 0)
      if (counters.length > 0) {
        orbitTl.fromTo(counters, { rotation: 0 }, { rotation: -120, ease: "none" }, 0)
      }

      // Central Chief mark gently scales & pulses with scroll
      const centerTl = gsap.timeline({
        scrollTrigger: {
          trigger: section,
          start: "top 65%",
          end: "bottom bottom",
          scrub: 0.5,
          invalidateOnRefresh: true,
        },
      })
      centerTl
        .fromTo(centerWrap, { scale: 0.88 }, { scale: 1.06, duration: 0.55, ease: "power1.out" })
        .to(centerWrap, { scale: 0.96, duration: 0.45, ease: "power1.in" })

      // Bottom scroll-driven soft frosted transition into the dark Distraction frame
      if (overlay) {
        ScrollTrigger.create({
          trigger: section,
          start: "55% bottom",
          end: "bottom bottom",
          scrub: 0.4,
          onUpdate: (self) => {
            overlay.style.setProperty("--progress", self.progress.toFixed(3))
            if (darkFade) {
              const fadeT = Math.max(0, (self.progress - 0.35) / 0.65)
              darkFade.style.opacity = (fadeT * 0.92).toFixed(3)
            }
          },
        })
      }
    }, section)

    return () => {
      ctx.revert()
    }
  }, [reducedMotion])

  // Gentle idle orbit drift when in view (zero CPU when offscreen)
  useEffect(() => {
    const driftRing = driftRingRef.current
    if (!driftRing || reducedMotion) {
      driftTlRef.current?.kill()
      driftTlRef.current = null
      if (driftRing) gsap.set(driftRing, { rotation: 0 })
      return
    }

    ensureGsap()
    const counters = driftCounterRefs.current.filter(
      (el): el is HTMLDivElement => el !== null,
    )

    const tl = gsap.timeline({ paused: !inViewRef.current, repeat: -1 })
    tl.to(driftRing, { rotation: 360, duration: 96, ease: "none" }, 0)
    if (counters.length > 0) {
      tl.to(counters, { rotation: -360, duration: 96, ease: "none" }, 0)
    }
    driftTlRef.current = tl

    return () => {
      tl.kill()
      driftTlRef.current = null
    }
  }, [reducedMotion])

  // Pause / resume drift strictly on visibility change
  useEffect(() => {
    const tl = driftTlRef.current
    if (!tl) return
    if (inView && !reducedMotion) {
      tl.play()
    } else {
      tl.pause()
    }
  }, [inView, reducedMotion])

  const handleOrbitItemEnter = () => {
    const tl = driftTlRef.current
    if (tl && !reducedMotion) {
      gsap.to(tl, { timeScale: 0.12, duration: 0.4, ease: "power2.out" })
    }
  }

  const handleOrbitItemLeave = () => {
    const tl = driftTlRef.current
    if (tl && !reducedMotion) {
      gsap.to(tl, { timeScale: 1, duration: 0.5, ease: "power2.out" })
    }
  }

  const isAlive = inView && !reducedMotion

  return (
    <section
      ref={sectionRef}
      id="what-is-mango"
      className="relative z-10 min-h-[160vh] bg-[var(--color-grey)] lg:h-[220lvh]"
    >
      {/* Left/right architectural vertical margin hairlines spanning full sticky travel */}
      <div
        aria-hidden="true"
        className="pointer-events-none absolute inset-y-0 right-[var(--cont)] left-[var(--cont)] border-x border-[var(--color-border)] max-sm:border-[var(--color-border-mobile)]"
      />

      {/* Sticky stage */}
      <div className="sticky top-0 flex min-h-[100svh] flex-col justify-between overflow-x-clip px-[var(--cont)] pt-[calc(var(--nav-space)+var(--spacing)*44)] pb-[calc(var(--spacing)*64)] max-sm:pt-[calc(var(--nav-space)+var(--spacing)*28)] max-sm:pb-[calc(var(--spacing)*40)] lg:min-h-[100lvh]">
        {/* Top row: eyebrow + giant editorial H3 */}
        <div className="loopsii-main-grid relative z-10 items-start gap-y-[calc(var(--spacing)*20)]">
          <p className="loopsii-note col-span-12 text-black/85 lg:col-span-3 lg:pl-[calc(var(--spacing)*20)]">
            {t("What is Mango Harness", "Qué es Mango Harness")}
          </p>

          <h2 className="loopsii-h3 col-span-12 text-black lg:col-span-8 lg:col-start-5 lg:pr-[calc(var(--spacing)*20)]">
            {t(
              "Mango Harness lets you run one Chief and specialized agents in one synced workspace. Less tab chaos, more shipped code.",
              "Mango Harness te permite dirigir a un Chief y agentes especializados en un solo espacio sincronizado. Menos caos de pestañas, más código publicado.",
            )}
          </h2>
        </div>

        {/* Center stage: Chief + 8 orbiting animated Fold avatars + right note */}
        <div className="loopsii-main-grid relative z-10 my-auto items-center gap-y-[calc(var(--spacing)*40)] py-[calc(var(--spacing)*28)]">
          {/* Orbit cluster */}
          <div className="col-span-12 flex items-center justify-center lg:col-span-4 lg:col-start-5">
            <div
              className="relative flex items-center justify-center"
              style={
                {
                  width: `calc(var(--orbit-u) * ${String(ORBIT_DIAMETER_U)})`,
                  height: `calc(var(--orbit-u) * ${String(ORBIT_DIAMETER_U)})`,
                  "--orbit-u":
                    "min(calc(var(--spacing) * 0.9), calc(100lvh / 1280), calc((100vw - 2 * var(--cont)) / 560))",
                } as CSSProperties
              }
            >
              {/* Subtle dashed circular orbit track */}
              <svg
                className="pointer-events-none absolute inset-0 h-full w-full"
                viewBox={`0 0 ${String(ORBIT_DIAMETER_U)} ${String(ORBIT_DIAMETER_U)}`}
                fill="none"
                aria-hidden="true"
              >
                <circle
                  cx={ORBIT_RADIUS_U}
                  cy={ORBIT_RADIUS_U}
                  r={ORBIT_RADIUS_U}
                  stroke="rgba(0,0,0,0.14)"
                  strokeWidth="1"
                  strokeDasharray="3 6"
                />
                <circle
                  cx={ORBIT_RADIUS_U}
                  cy={ORBIT_RADIUS_U}
                  r={126}
                  stroke="rgba(0,0,0,0.06)"
                  strokeWidth="1"
                />
              </svg>

              {/* Central Chief centerpiece avatar */}
              <div
                ref={centerWrapRef}
                className="group relative z-20 flex items-center justify-center rounded-full bg-white p-[calc(var(--orbit-u)*16)] shadow-[0_14px_40px_-14px_rgba(0,0,0,0.16),inset_0_0_0_1px_rgba(0,0,0,0.08)] will-change-transform"
                style={{
                  width: `calc(var(--orbit-u) * ${String(CHIEF_SIZE_U)})`,
                  height: `calc(var(--orbit-u) * ${String(CHIEF_SIZE_U)})`,
                }}
              >
                {/* Soft coral halo ring */}
                <span
                  aria-hidden="true"
                  className="pointer-events-none absolute inset-[calc(var(--orbit-u)*-10)] -z-10 rounded-full bg-[#fa8e66]/20 ring-1 ring-[#fa8e66]/35"
                />
                <MangoFoldAvatar
                  shape="slender"
                  eyes="happy"
                  hoverEyes="excited"
                  color="#f8c48d"
                  responsive
                  animated={isAlive}
                  trackPointer={isAlive}
                  interactive
                  seed={100}
                  ariaLabel={t("Chief — Mango Harness orchestrator", "Chief — orquestador de Mango Harness")}
                />
                <span className="pointer-events-none absolute -bottom-[calc(var(--orbit-u)*34)] left-1/2 -translate-x-1/2 translate-y-1 rounded-full bg-black px-2.5 py-1 font-mono text-[10px] tracking-[0.06em] whitespace-nowrap text-white uppercase opacity-0 transition-all duration-200 group-hover:translate-y-0 group-hover:opacity-100">
                  {t("Chief · Orchestrator", "Chief · Orquestador")}
                </span>
              </div>

              {/* ScrollTrigger-scrubbed ring (0 -> 120deg) */}
              <div
                ref={scrollRingRef}
                className="pointer-events-none absolute inset-0 z-10 will-change-transform"
              >
                {/* Gentle idle drift ring (paused offscreen & reduced-motion) */}
                <div
                  ref={driftRingRef}
                  className="pointer-events-none relative h-full w-full will-change-transform"
                >
                  {ORBIT_ITEMS.map((item, idx) => {
                    const rad = (item.angleDeg * Math.PI) / 180
                    const leftPct =
                      ((ORBIT_RADIUS_U + ORBIT_RADIUS_U * Math.cos(rad)) / ORBIT_DIAMETER_U) * 100
                    const topPct =
                      ((ORBIT_RADIUS_U + ORBIT_RADIUS_U * Math.sin(rad)) / ORBIT_DIAMETER_U) * 100
                    const label = lang === "es" ? item.labelEs : item.labelEn

                    return (
                      <div
                        key={item.id}
                        className="pointer-events-auto absolute -translate-x-1/2 -translate-y-1/2 hover:z-40 focus-within:z-40"
                        style={{
                          left: `${leftPct.toFixed(3)}%`,
                          top: `${topPct.toFixed(3)}%`,
                          width: `calc(var(--orbit-u) * ${String(item.sizeU)})`,
                          height: `calc(var(--orbit-u) * ${String(item.sizeU)})`,
                        }}
                        onPointerEnter={handleOrbitItemEnter}
                        onPointerLeave={handleOrbitItemLeave}
                      >
                        {/* Counter-rotation for scroll scrub so avatar stays upright */}
                        <div
                          ref={(el) => {
                            scrollCounterRefs.current[idx] = el
                          }}
                          className="h-full w-full will-change-transform"
                        >
                          {/* Counter-rotation for idle drift so avatar stays upright */}
                          <div
                            ref={(el) => {
                              driftCounterRefs.current[idx] = el
                            }}
                            className="group relative h-full w-full will-change-transform"
                          >
                            <div
                              tabIndex={0}
                              className="relative flex h-full w-full items-center justify-center p-[11%] shadow-[0_8px_24px_-10px_rgba(0,0,0,0.14),inset_0_0_0_1px_rgba(0,0,0,0.08)] outline-none transition-transform duration-300 ease-out hover:scale-110 focus-visible:scale-110 focus-visible:ring-2 focus-visible:ring-black"
                              style={{
                                backgroundColor: item.tileBg,
                                borderRadius: item.rounded,
                              }}
                              aria-label={label}
                            >
                              <MangoFoldAvatar
                                shape={item.shape}
                                eyes={item.eyes}
                                hoverEyes={item.hoverEyes}
                                color={item.color}
                                responsive
                                animated={isAlive}
                                trackPointer={isAlive}
                                interactive
                                seed={item.seed}
                              />
                            </div>

                            {/* Upright role micro-tooltip on hover / keyboard focus */}
                            <span
                              role="tooltip"
                              className="pointer-events-none absolute top-full left-1/2 mt-1.5 -translate-x-1/2 translate-y-1 rounded-full bg-black px-2 py-0.5 font-mono text-[10px] tracking-[0.06em] whitespace-nowrap text-white uppercase opacity-0 shadow-sm transition-all duration-200 group-hover:translate-y-0 group-hover:opacity-100 group-focus-within:translate-y-0 group-focus-within:opacity-100"
                            >
                              {label}
                            </span>
                          </div>
                        </div>
                      </div>
                    )
                  })}
                </div>
              </div>
            </div>
          </div>

          {/* Right side editorial note */}
          <div className="col-span-12 lg:col-span-3 lg:col-start-10 lg:pr-[calc(var(--spacing)*20)]">
            <p className="max-w-[26ch] text-[clamp(15.5px,calc(19*var(--spacing)),22px)] leading-[1.35] font-medium tracking-[-0.02em] text-black max-lg:mx-auto max-lg:text-center">
              {t(
                "Every task follows a clean loop. Chief dispatches, agents execute, and memories compound across every project.",
                "Cada tarea sigue un loop limpio. Chief despacha, los agentes ejecutan y las memorias se acumulan en cada proyecto.",
              )}
            </p>
          </div>
        </div>

        {/* Minimal bottom scroll cue */}
        <div
          aria-hidden="true"
          className="relative z-10 flex items-center justify-between border-t border-black/10 pt-[calc(var(--spacing)*16)] font-mono text-[11px] tracking-[0.08em] text-black/45 uppercase lg:mx-[calc(var(--spacing)*20)]"
        >
          <span>{t("01 · The loop", "01 · El loop")}</span>
          <span>{t("Chief → Agents → Memory", "Chief → Agentes → Memoria")}</span>
        </div>

        {/* Bottom scroll-driven soft frosted transition into the dark Distraction frame */}
        <div
          ref={overlayRef}
          aria-hidden="true"
          className="pointer-events-none absolute inset-0 z-30 max-lg:hidden"
          style={
            {
              "--progress": "0",
              backdropFilter: "blur(calc(var(--progress) * 26px))",
              WebkitBackdropFilter: "blur(calc(var(--progress) * 26px))",
              maskImage:
                "linear-gradient(to top, black calc((var(--progress) / 0.6) * 125% - 25%), transparent calc((var(--progress) / 0.6) * 125%))",
              WebkitMaskImage:
                "linear-gradient(to top, black calc((var(--progress) / 0.6) * 125% - 25%), transparent calc((var(--progress) / 0.6) * 125%))",
            } as CSSProperties
          }
        />
        <div
          ref={darkFadeRef}
          aria-hidden="true"
          className="pointer-events-none absolute inset-x-0 bottom-0 z-30 h-[48%] opacity-0 max-lg:hidden"
          style={{
            background:
              "linear-gradient(to bottom, transparent 0%, rgba(12,12,12,0.55) 62%, #000000 100%)",
          }}
        />
      </div>
    </section>
  )
}
