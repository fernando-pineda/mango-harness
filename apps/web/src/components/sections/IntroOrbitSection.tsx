import { useEffect, useRef, type CSSProperties } from "react"
import { MangoFoldAvatar, type FoldEyesId, type FoldShapeId } from "@/components/avatars"
import { useLang } from "@/i18n/lang"
import { ensureGsap, gsap, ScrollTrigger, useInView, usePrefersReducedMotion } from "@/lib/motion"

interface OrbitAvatarSpec {
  readonly id: string
  readonly shape: FoldShapeId
  readonly color: string
  readonly eyes: FoldEyesId
  readonly hoverEyes: FoldEyesId
  readonly angleDeg: number
  readonly sizeU: number
  readonly labelEn: string
  readonly labelEs: string
  readonly seed: number
}

const ORBIT_DIAMETER_U = 390
const ORBIT_RADIUS_U = 195
const CENTER_SIZE_U = 168

// 8 orbiting colorful Fold avatars around the 390u monochrome dashed ring.
// Every avatar floats directly on #f5f5f3 — zero circles, cards, borders, or shadows underneath.
const ORBIT_ITEMS: readonly OrbitAvatarSpec[] = [
  {
    id: "pinned-bots",
    shape: "slender",
    color: "#f8c48d",
    eyes: "happy",
    hoverEyes: "excited",
    angleDeg: -82.6,
    sizeU: 92,
    labelEn: "Pinned Bots",
    labelEs: "Bots fijados",
    seed: 101,
  },
  {
    id: "bot-groups",
    shape: "pocket",
    color: "#8fb3f5",
    eyes: "curious",
    hoverEyes: "happy",
    angleDeg: -38.8,
    sizeU: 92,
    labelEn: "Bot Groups",
    labelEs: "Grupos de bots",
    seed: 102,
  },
  {
    id: "schedules",
    shape: "petal",
    color: "#d4ed95",
    eyes: "calm",
    hoverEyes: "wink",
    angleDeg: 2.6,
    sizeU: 90,
    labelEn: "Schedules",
    labelEs: "Horarios",
    seed: 103,
  },
  {
    id: "watchers",
    shape: "star",
    color: "#91dcf2",
    eyes: "focused",
    hoverEyes: "excited",
    angleDeg: 43.5,
    sizeU: 92,
    labelEn: "Watchers",
    labelEs: "Watchers",
    seed: 104,
  },
  {
    id: "floating-drawer",
    shape: "heart",
    color: "#f094d0",
    eyes: "wink",
    hoverEyes: "happy",
    angleDeg: 86.5,
    sizeU: 92,
    labelEn: "Floating Drawer",
    labelEs: "Cajón flotante",
    seed: 105,
  },
  {
    id: "journeys",
    shape: "cloud",
    color: "#a3e0df",
    eyes: "thinking",
    hoverEyes: "curious",
    angleDeg: 133.0,
    sizeU: 96,
    labelEn: "Journeys",
    labelEs: "Journeys",
    seed: 106,
  },
  {
    id: "memories-wiki",
    shape: "diamond",
    color: "#f97316",
    eyes: "excited",
    hoverEyes: "wink",
    angleDeg: -177.1,
    sizeU: 88,
    labelEn: "Memories & Wiki",
    labelEs: "Memorias y Wiki",
    seed: 107,
  },
  {
    id: "iphone-sync",
    shape: "escudo",
    color: "#f29191",
    eyes: "neutral",
    hoverEyes: "happy",
    angleDeg: -127.8,
    sizeU: 88,
    labelEn: "iPhone Sync",
    labelEs: "Sync iPhone",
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
  // subtle center breathing pulse, and bottom transition into the dark section.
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
        .fromTo(centerWrap, { scale: 0.9 }, { scale: 1.05, duration: 0.55, ease: "power1.out" })
        .to(centerWrap, { scale: 0.97, duration: 0.45, ease: "power1.in" })

      if (overlay) {
        ScrollTrigger.create({
          trigger: section,
          start: "75% bottom",
          end: "bottom bottom",
          scrub: 0.4,
          onUpdate: (self) => {
            overlay.style.setProperty("--progress", self.progress.toFixed(3))
            if (darkFade) {
              const fadeT = Math.max(0, (self.progress - 0.3) / 0.7)
              darkFade.style.opacity = (fadeT * 0.94).toFixed(3)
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
      id="bots"
      className="relative z-10 min-h-[120vh] bg-[#f5f5f3] lg:h-[175lvh]"
    >
      {/* Left/right architectural vertical margin hairlines spanning full sticky travel */}
      <div
        aria-hidden="true"
        className="pointer-events-none absolute inset-y-0 right-[var(--cont)] left-[var(--cont)] border-x border-[#e5e5e5]"
      />

      {/* Sticky stage */}
      <div className="sticky top-0 flex min-h-[100svh] flex-col justify-between overflow-x-clip px-[var(--cont)] pt-[calc(var(--nav-space)+var(--u)*44)] pb-[calc(var(--u)*52)] max-sm:pt-[calc(var(--nav-space)+var(--u)*28)] max-sm:pb-[calc(var(--u)*36)] lg:min-h-[100lvh]">
        {/* Top row: eyebrow + giant editorial H3 */}
        <div className="loopsii-main-grid relative z-10 items-start gap-y-[calc(var(--u)*20)]">
          <p className="loopsii-note col-span-12 text-[#6e6e73] lg:col-span-3 lg:pl-[calc(var(--u)*20)]">
            {t("What is Mango Harness", "Qué es Mango Harness")}
          </p>

          <h2 className="loopsii-h3 col-span-12 text-[#1c1c1e] lg:col-span-8 lg:col-start-5 lg:pr-[calc(var(--u)*20)]">
            {t(
              "Today Mango Harness is all bots. Pin your top three, nest specialist groups, and let them work while you ship.",
              "Hoy Mango Harness es solo bots. Fija tus tres favoritos, anida grupos especialistas y déjalos trabajar mientras publicas.",
            )}
          </h2>
        </div>

        {/* Center stage: Flower bot + 8 orbiting animated Fold avatars + right editorial note */}
        <div className="loopsii-main-grid relative z-10 my-auto items-center gap-y-[calc(var(--u)*40)] py-[calc(var(--u)*24)]">
          {/* Orbit cluster */}
          <div className="col-span-12 flex items-center justify-center lg:col-span-4 lg:col-start-5">
            <div
              className="relative flex items-center justify-center"
              style={
                {
                  width: `calc(var(--orbit-u) * ${String(ORBIT_DIAMETER_U)})`,
                  height: `calc(var(--orbit-u) * ${String(ORBIT_DIAMETER_U)})`,
                  "--orbit-u":
                    "min(calc(var(--u) * 0.9), calc(100lvh / 1280), calc((100vw - 2 * var(--cont)) / 540))",
                } as CSSProperties
              }
            >
              {/* Crisp monochrome dashed circular orbit track */}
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
                  stroke="#d4d4d4"
                  strokeWidth="1"
                  strokeDasharray="3 6"
                />
                <circle
                  cx={ORBIT_RADIUS_U}
                  cy={ORBIT_RADIUS_U}
                  r={126}
                  stroke="#e5e5e5"
                  strokeWidth="1"
                />
              </svg>

              {/* Central Fold avatar floating directly on #f5f5f3 — zero circle backing or card */}
              <div
                ref={centerWrapRef}
                className="group relative z-20 flex items-center justify-center will-change-transform"
                style={{
                  width: `calc(var(--orbit-u) * ${String(CENTER_SIZE_U)})`,
                  height: `calc(var(--orbit-u) * ${String(CENTER_SIZE_U)})`,
                }}
              >
                <MangoFoldAvatar
                  shape="flower"
                  eyes="happy"
                  hoverEyes="excited"
                  color="#b494f0"
                  responsive
                  animated={isAlive}
                  trackPointer={isAlive}
                  interactive
                  seed={100}
                  ariaLabel={t("Persistent bots in Mango Harness", "Bots persistentes en Mango Harness")}
                />
                <span
                  role="tooltip"
                  className="pointer-events-none absolute -bottom-[calc(var(--orbit-u)*32)] left-1/2 -translate-x-1/2 translate-y-1 rounded-full bg-[#1c1c1e] px-2.5 py-1 font-mono text-[10px] tracking-[0.06em] whitespace-nowrap text-white uppercase opacity-0 transition-all duration-200 group-hover:translate-y-0 group-hover:opacity-100"
                >
                  {t("Persistent Bots", "Bots persistentes")}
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
                            {/* Floating Fold avatar directly on #f5f5f3 — zero circle/card underneath */}
                            <div
                              tabIndex={0}
                              className="relative flex h-full w-full items-center justify-center rounded-full outline-none transition-transform duration-300 ease-out hover:scale-110 focus-visible:scale-110 focus-visible:outline-2 focus-visible:outline-offset-4 focus-visible:outline-[#1c1c1e]"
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

                            {/* Upright monochrome micro-tooltip on hover / keyboard focus */}
                            <span
                              role="tooltip"
                              className="pointer-events-none absolute top-full left-1/2 mt-1.5 -translate-x-1/2 translate-y-1 rounded-full bg-[#1c1c1e] px-2.5 py-1 font-mono text-[10px] tracking-[0.06em] whitespace-nowrap text-white uppercase opacity-0 transition-all duration-200 group-hover:translate-y-0 group-hover:opacity-100 group-focus-within:translate-y-0 group-focus-within:opacity-100"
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
          <div className="col-span-12 lg:col-span-3 lg:col-start-10 lg:pr-[calc(var(--u)*20)]">
            <p className="max-w-[28ch] text-[clamp(15.5px,calc(19*var(--u)),21px)] leading-[1.38] font-medium tracking-[-0.02em] text-[#1c1c1e] max-lg:mx-auto max-lg:text-center">
              {t(
                "Idle bots sleep to stay quiet. They wake on @mentions, schedules, or watchers — and open a floating deployed-agent drawer only when delegating work.",
                "Los bots inactivos duermen en silencio. Despiertan con @menciones, horarios o watchers — y abren un cajón flotante de agentes solo al delegar trabajo.",
              )}
            </p>
          </div>
        </div>

        {/* Minimal bottom scroll cue */}
        <div
          aria-hidden="true"
          className="relative z-10 flex items-center justify-between border-t border-[#e5e5e5] pt-[calc(var(--u)*16)] font-mono text-[11px] tracking-[0.08em] text-[#6e6e73] uppercase lg:mx-[calc(var(--u)*20)]"
        >
          <span>{t("01 · Bots-only loop", "01 · Loop de bots")}</span>
          <span>{t("Bots → Groups → Memories", "Bots → Grupos → Memorias")}</span>
        </div>

        {/* Bottom scroll-driven soft monochrome transition into the dark section */}
        <div
          ref={overlayRef}
          aria-hidden="true"
          className="pointer-events-none absolute inset-0 z-30 max-lg:hidden"
          style={
            {
              "--progress": "0",
              backdropFilter: "blur(calc(var(--progress) * 24px))",
              WebkitBackdropFilter: "blur(calc(var(--progress) * 24px))",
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
              "linear-gradient(to bottom, transparent 0%, rgba(17,17,19,0.55) 62%, #111113 100%)",
          }}
        />
      </div>
    </section>
  )
}
