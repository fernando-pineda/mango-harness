import {
  useCallback,
  useEffect,
  useRef,
  useState,
  type CSSProperties,
  type KeyboardEvent,
  type PointerEvent,
} from "react"
import { MangoFoldAvatar, type FoldEyesId, type FoldShapeId } from "@/components/avatars"
import { useLang, type LocalizedText } from "@/i18n/lang"
import { useInView, usePrefersReducedMotion } from "@/lib/motion"

interface TestimonialStory {
  readonly id: string
  readonly name: string
  readonly role: LocalizedText
  readonly headline: LocalizedText
  readonly quote: LocalizedText
  readonly tileColor: string
  readonly shape: FoldShapeId
  readonly avatarColor: string
  readonly expression: FoldEyesId
  readonly hoverExpression: FoldEyesId
}

const STORIES: readonly TestimonialStory[] = [
  {
    id: "diego-m",
    name: "Diego M.",
    role: {
      en: "Solo Rust & Swift builder",
      es: "Builder independiente de Rust y Swift",
    },
    headline: {
      en: "Four branches move forward before lunch.",
      es: "Cuatro ramas avanzan antes del almuerzo.",
    },
    quote: {
      en: "Chief routes each #project request into its own isolated git worktree, so Claude Code and Codex never step on each other. Watching quota bars side by side cut my wasted retries to almost zero.",
      es: "Chief enruta cada pedido de #proyecto a su propio git worktree aislado, así Claude Code y Codex nunca se pisan. Ver las cuotas lado a lado redujo mis reintentos fallidos casi a cero.",
    },
    tileColor: "#c4f041",
    shape: "pocket",
    avatarColor: "#f8c48d",
    expression: "happy",
    hoverExpression: "excited",
  },
  {
    id: "camila-r",
    name: "Camila R.",
    role: {
      en: "Indie studio lead",
      es: "Líder de estudio independiente",
    },
    headline: {
      en: "Design review happens right on the frames.",
      es: "La revisión de diseño vive sobre las capturas.",
    },
    quote: {
      en: "Agents finish UI updates and publish Light and Dark captures straight to Journeys. I drop numbered comments on the exact button that feels off and the reply loops back to the author agent.",
      es: "Los agentes terminan cambios de interfaz y publican capturas Claro y Oscuro en Journeys. Fijo comentarios numerados justo en el botón que necesita ajuste y el hilo vuelve al agente autor.",
    },
    tileColor: "#bce6fa",
    shape: "flower",
    avatarColor: "#f094d0",
    expression: "curious",
    hoverExpression: "wink",
  },
  {
    id: "tomas-v",
    name: "Tomás V.",
    role: {
      en: "Staff platform engineer",
      es: "Ingeniero staff de plataforma",
    },
    headline: {
      en: "One local gateway instead of five fragile configs.",
      es: "Un solo gateway local en lugar de cinco configs frágiles.",
    },
    quote: {
      en: "Running MCPJungle on loopback with per-tool toggles means every provider shares the exact same connectors. No patched CLIs, no mystery prompts, and every change updates in lockstep.",
      es: "Correr MCPJungle en loopback con interruptores por herramienta hace que cada proveedor comparta los mismos conectores. Sin CLIs parcheados, sin prompts ocultos y con actualizaciones sincronizadas.",
    },
    tileColor: "#fa8e66",
    shape: "escudo",
    avatarColor: "#a2e2bc",
    expression: "focused",
    hoverExpression: "happy",
  },
  {
    id: "hannah-k",
    name: "Hannah K.",
    role: {
      en: "Mobile + backend founder",
      es: "Fundadora móvil y backend",
    },
    headline: {
      en: "I unblock agents from the train on my iPhone.",
      es: "Desbloqueo agentes desde el tren en mi iPhone.",
    },
    quote: {
      en: "Pairing once over private Tailscale gave me live WebSocket sync, push alerts, and the same bot groups in SwiftUI. Checking scheduled runs and answering a supervisor takes ten seconds.",
      es: "Emparejar una vez por Tailscale privado me dio sync WebSocket en vivo, alertas push y los mismos grupos de bots en SwiftUI. Revisar horarios y responder a un supervisor toma diez segundos.",
    },
    tileColor: "#aac2aa",
    shape: "diamond",
    avatarColor: "#8fb3f5",
    expression: "excited",
    hoverExpression: "happy",
  },
  {
    id: "samir-p",
    name: "Samir P.",
    role: {
      en: "Open-source maintainer",
      es: "Mantenedor de código abierto",
    },
    headline: {
      en: "Every session leaves behind a sharper #project wiki.",
      es: "Cada sesión deja una wiki de #proyecto más precisa.",
    },
    quote: {
      en: "When a tricky CI fix finishes, the background read-only reviewer distills what mattered into project memory. The next agent starts informed instead of repeating yesterday's dead ends.",
      es: "Cuando termina un arreglo difícil de CI, la revisión solo lectura destila lo importante en la memoria del proyecto. El siguiente agente arranca informado sin repetir errores de ayer.",
    },
    tileColor: "#f3bd77",
    shape: "star",
    avatarColor: "#18181b",
    expression: "calm",
    hoverExpression: "curious",
  },
]

const TOTAL = STORIES.length
const SLIDES = [...STORIES, ...STORIES]
const AUTOPLAY_MS = 5000

interface NotchedMetrics {
  readonly path: string
  readonly width: number
  readonly height: number
  readonly rowHeight: number
  readonly avatarSize: number
}

function wrapIndex(value: number, count: number): number {
  const half = count / 2
  const mod = (((value + half) % count) + count) % count
  return mod - half
}

function clamp(value: number, min: number, max: number): number {
  return Math.min(max, Math.max(min, value))
}

function buildNotchedPath(
  width: number,
  height: number,
  rowHeight: number,
  sideWidth: number,
  radius: number,
): string {
  const s = width
  const c = height
  const l = Math.min(Math.max(rowHeight, radius * 2), c - radius)
  const u = Math.min(Math.max(sideWidth, radius * 2), s - radius)
  const f = 0.5
  const d = Math.max(4, Math.min(radius, (s - u) / 2, (c - l) / 2, l / 2))
  const p = d - f

  return [
    `M ${String(u + d)} ${String(f)}`,
    `L ${String(s - d)} ${String(f)}`,
    `A ${String(p)} ${String(p)} 0 0 1 ${String(s - f)} ${String(d)}`,
    `L ${String(s - f)} ${String(c - d)}`,
    `A ${String(p)} ${String(p)} 0 0 1 ${String(s - d)} ${String(c - f)}`,
    `L ${String(d)} ${String(c - f)}`,
    `A ${String(p)} ${String(p)} 0 0 1 ${String(f)} ${String(c - d)}`,
    `L ${String(f)} ${String(l + d)}`,
    `A ${String(p)} ${String(p)} 0 0 1 ${String(d)} ${String(l + f)}`,
    `L ${String(u - d)} ${String(l + f)}`,
    `A ${String(p)} ${String(p)} 0 0 0 ${String(u - f)} ${String(l - d)}`,
    `L ${String(u - f)} ${String(d)}`,
    `A ${String(p)} ${String(p)} 0 0 1 ${String(u + d)} ${String(f)}`,
    "Z",
  ].join(" ")
}

export function TestimonialsSection() {
  const { t, pick } = useLang()
  const sectionRef = useRef<HTMLElement>(null)
  const stageRef = useRef<HTMLDivElement>(null)
  const trackRef = useRef<HTMLDivElement>(null)
  const slideRefs = useRef<(HTMLDivElement | null)[]>([])
  const paperRefs = useRef<(HTMLDivElement | null)[]>([])
  const wireRefs = useRef<(HTMLDivElement | null)[]>([])
  const avatarWrapRefs = useRef<(HTMLDivElement | null)[]>([])
  const odometerRef = useRef<HTMLDivElement>(null)

  const inView = useInView(sectionRef, "120px 0px")
  const reducedMotion = usePrefersReducedMotion()

  const [activeIndex, setActiveIndex] = useState(0)
  const [revealKey, setRevealKey] = useState(0)
  const [isDraggingUI, setIsDraggingUI] = useState(false)
  const [isHovered, setIsHovered] = useState(false)
  const [hasFocusWithin, setHasFocusWithin] = useState(false)
  const [metrics, setMetrics] = useState<NotchedMetrics>({
    path: "",
    width: 600,
    height: 360,
    rowHeight: 240,
    avatarSize: 132,
  })

  // Mutable animation state (zero React re-renders per frame)
  const animRef = useRef({
    current: 0,
    target: 0,
    cardWidth: 600,
    gap: 330,
    edge: 20,
    slot: 930,
    isDragging: false,
    axisLocked: null as null | "x" | "y",
    pointerId: -1,
    startX: 0,
    startY: 0,
    startTarget: 0,
    movedDistance: 0,
    rafId: 0,
    lastTs: 0,
    activeLogical: 0,
  })

  const applyFrame = useCallback(() => {
    const state = animRef.current
    const { current, cardWidth, edge, slot } = state
    const lens = cardWidth / 2 + edge

    for (let i = 0; i < SLIDES.length; i += 1) {
      const slideEl = slideRefs.current[i]
      if (!slideEl) continue

      const r = wrapIndex(current + i, SLIDES.length)
      const tx = (r - i) * slot
      slideEl.style.transform = `translate3d(${tx.toFixed(2)}px, 0, 0)`

      const leftEdge = r * slot - cardWidth / 2
      const clipLeft = Math.min(cardWidth, Math.max(0, -lens - leftEdge))
      const clipRight = Math.min(cardWidth, Math.max(0, leftEdge + cardWidth - lens))
      const fullyPaper = clipLeft + clipRight < 0.5
      const fullyWire = clipLeft + clipRight >= cardWidth - 0.5

      const paperEl = paperRefs.current[i]
      if (paperEl) {
        paperEl.style.clipPath = `inset(0px ${clipRight.toFixed(2)}px 0px ${clipLeft.toFixed(2)}px)`
        paperEl.style.visibility = fullyWire ? "hidden" : "visible"
      }

      const wireEl = wireRefs.current[i]
      if (wireEl) {
        if (fullyPaper) {
          wireEl.style.visibility = "hidden"
        } else {
          wireEl.style.visibility = "visible"
          if (clipLeft > 0.5 && clipRight <= 0.5) {
            wireEl.style.clipPath = `inset(0px ${(cardWidth - clipLeft).toFixed(2)}px 0px 0px)`
          } else if (clipRight > 0.5 && clipLeft <= 0.5) {
            wireEl.style.clipPath = `inset(0px 0px 0px ${(cardWidth - clipRight).toFixed(2)}px)`
          } else {
            wireEl.style.clipPath = "inset(0px 0px 0px 0px)"
          }
        }
      }

      const avatarEl = avatarWrapRefs.current[i]
      if (avatarEl) {
        const clamped = clamp(r, -1, 1)
        const shiftX = (clamped * -12).toFixed(2)
        const scaleVal = (1 + Math.abs(clamped) * 0.16).toFixed(3)
        avatarEl.style.transform = `translate3d(${shiftX}%, 0, 0) scale(${scaleVal})`
      }
    }

    const odometerEl = odometerRef.current
    if (odometerEl) {
      const normalized = ((-current % TOTAL) + TOTAL) % TOTAL
      odometerEl.style.transform = `translate3d(0, ${(-normalized).toFixed(4)}em, 0)`
    }
  }, [])

  const scheduleTickRef = useRef<() => void>(() => {})

  useEffect(() => {
    const animState = animRef.current
    const step = (ts: number) => {
      const state = animState
      const prevTs = state.lastTs || ts
      const dt = Math.min(0.05, Math.max(0.001, (ts - prevTs) / 1000))
      state.lastTs = ts

      if (reducedMotion) {
        state.current = state.target
      } else {
        const lerpFactor = state.isDragging ? 0.08 : 0.22
        const alpha = 1 - Math.exp(-(1 / lerpFactor) * dt)
        state.current += (state.target - state.current) * alpha
      }

      applyFrame()

      const nearest = ((-Math.round(state.current) % TOTAL) + TOTAL) % TOTAL
      if (nearest !== state.activeLogical) {
        state.activeLogical = nearest
        setActiveIndex(nearest)
        setRevealKey((k) => k + 1)
      }

      const settled =
        !state.isDragging &&
        Math.abs(state.target - state.current) < 0.0004 &&
        Math.abs(state.target - Math.round(state.target)) < 0.0004

      if (settled) {
        state.current = Math.round(state.target)
        state.target = state.current
        applyFrame()
        state.rafId = 0
        state.lastTs = 0
        return
      }

      state.rafId = window.requestAnimationFrame(step)
    }

    scheduleTickRef.current = () => {
      if (animState.rafId === 0) {
        animState.lastTs = 0
        animState.rafId = window.requestAnimationFrame(step)
      }
    }

    return () => {
      if (animState.rafId !== 0) {
        window.cancelAnimationFrame(animState.rafId)
        animState.rafId = 0
      }
    }
  }, [applyFrame, reducedMotion])

  const measure = useCallback(() => {
    const stage = stageRef.current
    const firstSlide = slideRefs.current[0]
    if (!stage || !firstSlide) return

    const firstPaper = paperRefs.current[0]
    const cardEl = firstPaper?.parentElement
    if (!cardEl) return

    const stageStyles = getComputedStyle(stage)
    const edge = Number.parseFloat(stageStyles.paddingTop) || 20
    const cardRect = cardEl.getBoundingClientRect()
    const slideRect = firstSlide.getBoundingClientRect()
    const rowEl = firstPaper.querySelector<HTMLElement>(".mh-testi-row")
    const sideEl = firstPaper.querySelector<HTMLElement>(".mh-testi-side")
    const footEl = firstPaper.querySelector<HTMLElement>(".mh-testi-foot")
    const photoEl = firstPaper.querySelector<HTMLElement>(".mh-testi-photo")

    if (cardRect.width <= 0 || cardRect.height <= 0) return

    const state = animRef.current
    state.cardWidth = cardRect.width
    state.slot = Math.max(slideRect.width, cardRect.width + 20)
    state.gap = Math.max(0, state.slot - state.cardWidth)
    state.edge = edge

    const rowHeight = rowEl ? rowEl.getBoundingClientRect().height : cardRect.height * 0.68
    const sideWidth = sideEl ? sideEl.getBoundingClientRect().width : cardRect.width * 0.28
    const radius = footEl ? Number.parseFloat(getComputedStyle(footEl).borderBottomLeftRadius) || 20 : 20
    const photoW = photoEl ? photoEl.getBoundingClientRect().width : 150
    const avatarSize = Math.max(54, Math.min(180, Math.round(photoW * 0.84)))

    setMetrics({
      path: buildNotchedPath(cardRect.width, cardRect.height, rowHeight, sideWidth, radius),
      width: cardRect.width,
      height: cardRect.height,
      rowHeight,
      avatarSize,
    })

    applyFrame()
  }, [applyFrame])

  useEffect(() => {
    const stage = stageRef.current
    if (!stage) return

    measure()
    const ro = new ResizeObserver(() => {
      measure()
    })
    ro.observe(stage)

    return () => {
      ro.disconnect()
    }
  }, [measure])

  // Re-measure when language changes (Spanish quotes may slightly alter height)
  useEffect(() => {
    const id = window.requestAnimationFrame(() => {
      measure()
    })
    return () => {
      window.cancelAnimationFrame(id)
    }
  }, [pick, measure])

  const goDelta = useCallback(
    (delta: number) => {
      const state = animRef.current
      state.target = Math.round(state.target) + delta
      if (reducedMotion) {
        state.current = state.target
        applyFrame()
        const nearest = ((-Math.round(state.current) % TOTAL) + TOTAL) % TOTAL
        state.activeLogical = nearest
        setActiveIndex(nearest)
        setRevealKey((k) => k + 1)
      } else {
        scheduleTickRef.current()
      }
    },
    [applyFrame, reducedMotion],
  )

  const handlePrev = useCallback(() => {
    goDelta(1)
  }, [goDelta])

  const handleNext = useCallback(() => {
    goDelta(-1)
  }, [goDelta])

  // Autoplay: 5000ms interval, paused on hover, focus, drag, offscreen, or reduced motion
  useEffect(() => {
    if (!inView || reducedMotion || isHovered || hasFocusWithin || isDraggingUI) {
      return
    }
    const timer = window.setInterval(() => {
      goDelta(-1)
    }, AUTOPLAY_MS)
    return () => {
      window.clearInterval(timer)
    }
  }, [inView, reducedMotion, isHovered, hasFocusWithin, isDraggingUI, activeIndex, goDelta])

  const handlePointerDown = (event: PointerEvent<HTMLDivElement>) => {
    if (event.button !== 0 && event.pointerType === "mouse") return
    const target = event.target as HTMLElement | null
    if (target?.closest("button")) return

    const state = animRef.current
    state.isDragging = true
    state.axisLocked = null
    state.pointerId = event.pointerId
    state.startX = event.clientX
    state.startY = event.clientY
    state.startTarget = state.target
    state.movedDistance = 0
  }

  const handlePointerMove = (event: PointerEvent<HTMLDivElement>) => {
    const state = animRef.current
    if (!state.isDragging || state.pointerId !== event.pointerId) return

    const dx = event.clientX - state.startX
    const dy = event.clientY - state.startY
    state.movedDistance = Math.hypot(dx, dy)

    if (state.axisLocked === null && state.movedDistance > 5) {
      state.axisLocked = Math.abs(dx) >= Math.abs(dy) ? "x" : "y"
      if (state.axisLocked === "x") {
        setIsDraggingUI(true)
        event.currentTarget.setPointerCapture(event.pointerId)
      }
    }

    if (state.axisLocked === "x") {
      state.target = state.startTarget + dx / Math.max(200, state.slot)
      scheduleTickRef.current()
    }
  }

  const finishPointerDrag = (event: PointerEvent<HTMLDivElement>) => {
    const state = animRef.current
    if (!state.isDragging || state.pointerId !== event.pointerId) return

    const wasClick = state.movedDistance <= 6
    const wasHorizontal = state.axisLocked === "x"

    state.isDragging = false
    state.axisLocked = null
    state.pointerId = -1
    setIsDraggingUI(false)

    if (event.currentTarget.hasPointerCapture(event.pointerId)) {
      event.currentTarget.releasePointerCapture(event.pointerId)
    }

    if (wasClick) {
      const target = event.target as HTMLElement | null
      const slideEl = target?.closest<HTMLElement>("[data-slide-idx]")
      if (slideEl) {
        const idx = Number.parseInt(slideEl.dataset.slideIdx ?? "", 10)
        if (!Number.isNaN(idx)) {
          const offset = Math.round(wrapIndex(state.current + idx, SLIDES.length))
          if (offset !== 0) {
            goDelta(-offset)
            return
          }
        }
      }
    }

    if (wasHorizontal) {
      state.target = Math.round(state.target)
      scheduleTickRef.current()
    }
  }

  const handleKeyDown = (event: KeyboardEvent<HTMLElement>) => {
    if (event.key === "ArrowLeft") {
      event.preventDefault()
      handlePrev()
    } else if (event.key === "ArrowRight") {
      event.preventDefault()
      handleNext()
    }
  }

  const statusText = `${String(activeIndex + 1)} ${t("of", "de")} ${String(TOTAL)}`

  return (
    <section
      ref={sectionRef}
      id="testimonials"
      tabIndex={0}
      aria-roledescription="carousel"
      aria-label={t("Builder stories", "Historias de quienes construyen")}
      onKeyDown={handleKeyDown}
      onMouseEnter={() => {
        setIsHovered(true)
      }}
      onMouseLeave={() => {
        setIsHovered(false)
      }}
      onFocusCapture={() => {
        setHasFocusWithin(true)
      }}
      onBlurCapture={(e) => {
        if (!e.currentTarget.contains(e.relatedTarget)) {
          setHasFocusWithin(false)
        }
      }}
      className="mh-testi relative z-2 w-full overflow-x-clip py-[var(--section)] outline-none"
    >
      <style>{TESTIMONIALS_CSS}</style>

      <div className="loopsii-container mx-auto flex max-w-[var(--size-container-max)] flex-col items-center text-center">
        <div className="mb-[calc(var(--spacing)*16)] flex items-center gap-[calc(var(--spacing)*10)]">
          <span className="inline-block h-[8px] w-[8px] rounded-[2px] bg-[#fa8e66]" aria-hidden="true" />
          <p className="loopsii-note m-0 text-black/70">
            {t("Built for builders", "Hecho para quienes construyen")}
          </p>
        </div>
        <h2 className="loopsii-h2 m-0 max-w-[calc(var(--spacing)*900)] text-balance text-black">
          {t(
            "Real workflows from people shipping every day.",
            "Flujos reales de quienes envían código todos los días.",
          )}
        </h2>
      </div>

      <div
        ref={stageRef}
        className="mh-testi-stage relative mt-[calc(var(--spacing)*60)] max-sm:mt-[calc(var(--spacing)*40)]"
      >
        {/* Architectural Crosshair Frame */}
        <div className="mh-testi-frame pointer-events-none absolute inset-x-0 top-0 z-2" aria-hidden="true">
          <span className="mh-testi-hline absolute inset-x-0 top-0 h-px bg-[var(--t-line)]" />
          <span className="mh-testi-hline absolute inset-x-0 bottom-0 h-px bg-[var(--t-line)]" />
          <span className="mh-testi-vline is-inner" style={{ "--side": -1 } as CSSProperties} />
          <span className="mh-testi-vline is-inner" style={{ "--side": 1 } as CSSProperties} />
          <span className="mh-testi-vline is-outer hidden lg:block" style={{ "--side": -1 } as CSSProperties} />
          <span className="mh-testi-vline is-outer hidden lg:block" style={{ "--side": 1 } as CSSProperties} />
        </div>

        {/* Infinite Drag/Swipe Track */}
        <div
          ref={trackRef}
          onPointerDown={handlePointerDown}
          onPointerMove={handlePointerMove}
          onPointerUp={finishPointerDrag}
          onPointerCancel={finishPointerDrag}
          data-dragging={isDraggingUI ? "true" : "false"}
          className="mh-testi-track relative z-1 flex select-none touch-pan-y"
        >
          {SLIDES.map((story, slideIdx) => {
            const logicalIdx = slideIdx % TOTAL
            const isPrimaryCurrent = slideIdx === activeIndex
            const isDuplicate = slideIdx >= TOTAL
            const shouldReveal = isPrimaryCurrent || logicalIdx === activeIndex

            return (
              <div
                key={`${story.id}-${String(slideIdx)}`}
                data-slide-idx={slideIdx}
                ref={(el) => {
                  slideRefs.current[slideIdx] = el
                }}
                aria-hidden={isDuplicate || logicalIdx !== activeIndex}
                className="mh-testi-slide shrink-0"
              >
                <div className="mh-testi-card relative grid grid-cols-1">
                  {/* Layer 1: Blueprint Wireframe (outside lens) */}
                  <div
                    ref={(el) => {
                      wireRefs.current[slideIdx] = el
                    }}
                    aria-hidden="true"
                    className="mh-testi-layer mh-testi-wire col-start-1 row-start-1 flex flex-col"
                  >
                    <div className="mh-testi-row flex flex-1">
                      <div className="mh-testi-side flex shrink-0 flex-col">
                        <div className="mh-testi-photo mh-testi-photo--wire" />
                        <div className="mh-testi-plate mh-testi-plate--side flex-1" />
                      </div>
                      <div className="mh-testi-plate mh-testi-plate--quote flex-1">
                        <p className="mh-testi-headline invisible m-0">{pick(story.headline)}</p>
                        <blockquote className="mh-testi-quote invisible m-0">{pick(story.quote)}</blockquote>
                      </div>
                    </div>
                    <div className="mh-testi-plate mh-testi-plate--foot flex flex-col">
                      <span className="h-px w-full bg-black/25" />
                      <div className="mh-testi-sign flex items-baseline justify-between gap-4">
                        <span className="mh-testi-name font-display italic text-black/45">{story.name}</span>
                        <span className="loopsii-label text-black/40">{pick(story.role)}</span>
                      </div>
                    </div>
                  </div>

                  {/* Layer 2: Solid White Paper (inside crosshair lens) */}
                  <div
                    ref={(el) => {
                      paperRefs.current[slideIdx] = el
                    }}
                    className="mh-testi-layer mh-testi-paper col-start-1 row-start-1 flex flex-col"
                  >
                    <div className="mh-testi-row flex flex-1">
                      <div className="mh-testi-side flex shrink-0 flex-col">
                        <div
                          className="mh-testi-photo relative flex items-center justify-center overflow-hidden"
                          style={{ backgroundColor: story.tileColor }}
                        >
                          <div
                            ref={(el) => {
                              avatarWrapRefs.current[slideIdx] = el
                            }}
                            className="flex h-full w-full items-center justify-center will-change-transform"
                          >
                            <MangoFoldAvatar
                              shape={story.shape}
                              eyes={story.expression}
                              hoverEyes={story.hoverExpression}
                              color={story.avatarColor}
                              size={metrics.avatarSize}
                              seed={`testimonial-${story.id}-${String(slideIdx)}`}
                              animated={inView && !reducedMotion}
                              interactive
                              ariaLabel={`${story.name} — ${pick(story.role)}`}
                            />
                          </div>
                        </div>
                        <div className="mh-testi-plate mh-testi-plate--side flex-1 bg-white" />
                      </div>

                      <div className="mh-testi-plate mh-testi-plate--quote flex-1 bg-white">
                        <div
                          key={shouldReveal ? `${story.id}-${String(revealKey)}` : story.id}
                          className={shouldReveal && !reducedMotion ? "mh-testi-reveal" : undefined}
                        >
                          <div className="overflow-hidden">
                            <p className="mh-testi-headline mh-testi-line-1 m-0 text-black text-balance">
                              {pick(story.headline)}
                            </p>
                          </div>
                          <div className="overflow-hidden">
                            <blockquote className="mh-testi-quote mh-testi-line-2 m-0 text-black/80 text-pretty">
                              “{pick(story.quote)}”
                            </blockquote>
                          </div>
                        </div>
                      </div>
                    </div>

                    <div className="mh-testi-plate mh-testi-plate--foot flex flex-col bg-white">
                      <span className="h-px w-full bg-black" />
                      <div className="mh-testi-sign flex items-baseline justify-between gap-4">
                        <span className="mh-testi-name font-display italic text-black">{story.name}</span>
                        <span className="loopsii-label text-right text-black/65 max-sm:text-left">
                          {pick(story.role)}
                        </span>
                      </div>
                    </div>
                  </div>

                  {/* Single-Path Architectural SVG Perimeter */}
                  {metrics.path ? (
                    <svg
                      viewBox={`0 0 ${String(metrics.width)} ${String(metrics.height)}`}
                      className="pointer-events-none col-start-1 row-start-1 z-3 h-full w-full overflow-visible"
                      aria-hidden="true"
                    >
                      <path
                        d={metrics.path}
                        fill="none"
                        stroke="rgba(0, 0, 0, 0.22)"
                        strokeWidth={1}
                      />
                    </svg>
                  ) : null}
                </div>
              </div>
            )
          })}
        </div>

        {/* Navigation: Tilted ±30° Oval Arrows + Rolling Circular Odometer (no dots!) */}
        <div className="mh-testi-nav relative z-3 flex items-center justify-center gap-[10px]">
          <button
            type="button"
            onClick={handlePrev}
            aria-label={t("Previous story", "Historia anterior")}
            className="mh-testi-arrow is-prev group/arrow relative flex cursor-pointer items-center justify-center outline-none focus-visible:ring-2 focus-visible:ring-black/40"
          >
            <span className="mh-testi-oval" aria-hidden="true">
              <span className="mh-testi-wipe mh-testi-wipe-1" />
              <span className="mh-testi-wipe mh-testi-wipe-2" />
              <span className="mh-testi-wipe mh-testi-wipe-3" />
              <span className="mh-testi-wipe mh-testi-wipe-4" />
            </span>
            <svg viewBox="0 0 12 12" className="mh-testi-glyph relative z-2" aria-hidden="true">
              <path
                d="M7.5 2 L2.5 6 L7.5 10"
                fill="none"
                stroke="currentColor"
                strokeWidth="1.6"
                strokeLinecap="round"
                strokeLinejoin="round"
              />
            </svg>
          </button>

          <div
            className="mh-testi-counter loopsii-label flex items-center justify-center gap-[3px] rounded-full border border-[var(--t-line)] bg-[var(--color-grey)] text-black"
            aria-hidden="true"
          >
            <span className="relative inline-block h-[1em] overflow-hidden leading-none">
              <div ref={odometerRef} className="flex flex-col leading-none will-change-transform">
                {["01", "02", "03", "04", "05", "01"].map((digits, idx) => (
                  <span key={`${digits}-${String(idx)}`} className="block h-[1em] leading-none">
                    {digits}
                  </span>
                ))}
              </div>
            </span>
            <span className="opacity-35">/</span>
            <span className="opacity-55">0{TOTAL}</span>
          </div>

          <button
            type="button"
            onClick={handleNext}
            aria-label={t("Next story", "Siguiente historia")}
            className="mh-testi-arrow is-next group/arrow relative flex cursor-pointer items-center justify-center outline-none focus-visible:ring-2 focus-visible:ring-black/40"
          >
            <span className="mh-testi-oval" aria-hidden="true">
              <span className="mh-testi-wipe mh-testi-wipe-1" />
              <span className="mh-testi-wipe mh-testi-wipe-2" />
              <span className="mh-testi-wipe mh-testi-wipe-3" />
              <span className="mh-testi-wipe mh-testi-wipe-4" />
            </span>
            <svg viewBox="0 0 12 12" className="mh-testi-glyph relative z-2" aria-hidden="true">
              <path
                d="M4.5 2 L9.5 6 L4.5 10"
                fill="none"
                stroke="currentColor"
                strokeWidth="1.6"
                strokeLinecap="round"
                strokeLinejoin="round"
              />
            </svg>
          </button>
        </div>

        <p className="sr-only" aria-live="polite">
          {statusText}
        </p>
      </div>
    </section>
  )
}

const TESTIMONIALS_CSS = `
.mh-testi {
  --t-card: calc(var(--spacing) * 600);
  --t-gap: calc(var(--spacing) * 300);
  --t-edge: calc(var(--spacing) * 20);
  --t-slot: calc(var(--t-card) + var(--t-gap));
  --t-radius: calc(var(--spacing) * 20);
  --t-col: calc(var(--t-card) * 0.285);
  --t-notch: calc(var(--spacing) * 10);
  --t-nav-h: max(58px, calc(var(--spacing) * 66));
  --t-line: rgba(0, 0, 0, 0.2);
}

@media (max-width: 1023px) {
  .mh-testi {
    --t-card: calc(var(--spacing) * 560);
    --t-gap: calc(var(--spacing) * 64);
    --t-edge: calc(var(--spacing) * 16);
    --t-col: calc(var(--t-card) * 0.30);
  }
}

@media (max-width: 479px) {
  .mh-testi {
    --t-card: calc(var(--spacing) * 318);
    --t-gap: calc(var(--spacing) * 44);
    --t-edge: calc(var(--spacing) * 10);
    --t-radius: calc(var(--spacing) * 14);
    --t-col: calc(var(--t-card) * 0.24);
    --t-notch: calc(var(--spacing) * 6);
  }
}

.mh-testi-stage {
  padding-top: var(--t-edge);
}

.mh-testi-frame {
  bottom: calc(var(--t-nav-h) / 2);
}

.mh-testi-vline {
  position: absolute;
  top: 0;
  bottom: 0;
  width: 1px;
  background-color: var(--t-line);
  left: calc(50% + var(--side, 1) * var(--t-x));
}

.mh-testi-vline.is-inner {
  --t-x: calc(var(--t-card) / 2 + var(--t-edge));
}

.mh-testi-vline.is-outer {
  --t-x: calc(var(--t-card) / 2 + var(--t-gap) - var(--t-edge));
}

.mh-testi-vline::before,
.mh-testi-vline::after {
  content: "";
  position: absolute;
  left: 50%;
  width: max(6px, calc(var(--spacing) * 8));
  height: max(6px, calc(var(--spacing) * 8));
  background-color: #000000;
  transform: translate(-50%, -50%);
}

.mh-testi-vline::before { top: 0; }
.mh-testi-vline::after { top: 100%; }

.mh-testi-track {
  padding-left: calc(50% - var(--t-slot) / 2);
  cursor: grab;
}

.mh-testi-track[data-dragging="true"] {
  cursor: grabbing;
}

.mh-testi-slide {
  width: var(--t-slot);
  padding-inline: calc(var(--t-gap) / 2);
  will-change: transform;
}

.mh-testi-card {
  width: var(--t-card);
}

.mh-testi-layer {
  will-change: clip-path;
}

.mh-testi-side {
  width: var(--t-col);
}

.mh-testi-photo {
  width: calc(100% - var(--t-notch));
  aspect-ratio: 1;
  margin-bottom: var(--t-notch);
  border-radius: var(--t-radius) var(--t-radius) 0 var(--t-radius);
}

.mh-testi-photo--wire {
  border: 1px solid rgba(0, 0, 0, 0.25);
  background-color: transparent;
}

.mh-testi-plate--side {
  min-height: var(--t-radius);
  border-top-left-radius: var(--t-radius);
}

.mh-testi-plate--quote {
  padding: calc(var(--spacing) * 28) calc(var(--spacing) * 28) calc(var(--spacing) * 44);
  border-radius: var(--t-radius) var(--t-radius) var(--t-radius) 0;
}

.mh-testi-plate--foot {
  gap: calc(var(--spacing) * 14);
  padding: calc(var(--spacing) * 22) calc(var(--spacing) * 28) calc(var(--spacing) * 26);
  border-radius: 0 var(--t-radius) var(--t-radius) var(--t-radius);
}

.mh-testi-wire .mh-testi-plate {
  background-color: transparent;
  background-image:
    linear-gradient(90deg, rgba(255, 110, 110, 0.09) 1px, transparent 1px),
    linear-gradient(rgba(255, 110, 110, 0.09) 1px, transparent 1px);
  background-size: 26px 26px;
}

.mh-testi-paper .mh-testi-plate {
  background-color: #ffffff;
}

.mh-testi-headline {
  font-family: var(--font-display);
  font-size: max(17px, calc(var(--spacing) * 24));
  font-weight: 600;
  line-height: 1.18;
  letter-spacing: -0.024em;
  margin-bottom: calc(var(--spacing) * 14);
}

.mh-testi-quote {
  font-size: max(13px, calc(var(--spacing) * 17));
  font-weight: 450;
  line-height: 1.48;
  letter-spacing: -0.01em;
}

.mh-testi-name {
  font-size: max(18px, calc(var(--spacing) * 24));
  font-weight: 500;
  line-height: 1.1;
  letter-spacing: -0.02em;
}

@media (max-width: 479px) {
  .mh-testi-plate--quote {
    padding: 14px 14px 22px;
  }
  .mh-testi-plate--foot {
    gap: 10px;
    padding: 14px;
  }
  .mh-testi-sign {
    flex-direction: column;
    align-items: flex-start;
    gap: 4px;
  }
  .mh-testi-headline {
    font-size: 16px;
    margin-bottom: 8px;
  }
  .mh-testi-quote {
    font-size: 13px;
    line-height: 1.44;
  }
}

/* Masked text entrance when active slide changes */
@keyframes mh-testi-rise {
  from {
    transform: translate3d(0, 100%, 0);
    opacity: 0;
  }
  to {
    transform: translate3d(0, 0%, 0);
    opacity: 1;
  }
}

.mh-testi-reveal .mh-testi-line-1 {
  animation: mh-testi-rise 0.7s cubic-bezier(0.16, 1, 0.3, 1) both;
}

.mh-testi-reveal .mh-testi-line-2 {
  animation: mh-testi-rise 0.85s cubic-bezier(0.16, 1, 0.3, 1) 0.08s both;
}

/* Navigation Controls */
.mh-testi-nav {
  height: var(--t-nav-h);
  margin-top: calc(var(--spacing) * 86 - var(--t-nav-h) / 2);
}

@media (max-width: 479px) {
  .mh-testi-nav {
    margin-top: calc(56px - var(--t-nav-h) / 2);
  }
}

.mh-testi-counter {
  width: var(--t-nav-h);
  height: var(--t-nav-h);
  font-size: clamp(10px, calc(var(--spacing) * 12), 13px);
}

.mh-testi-arrow {
  width: calc(var(--t-nav-h) * 0.84);
  height: var(--t-nav-h);
  color: #000000;
  transition: transform 0.28s cubic-bezier(0.76, 0, 0.24, 1), color 0.35s ease;
}

.mh-testi-arrow:active {
  transform: scale(0.94);
}

.mh-testi-oval {
  position: absolute;
  top: 50%;
  left: 50%;
  width: calc(var(--t-nav-h) * 0.76);
  height: calc(var(--t-nav-h) * 1.08);
  border: 1px solid #000000;
  border-radius: 50%;
  overflow: hidden;
  background-color: var(--color-grey);
  transform: translate(-50%, -50%) rotate(30deg);
}

.mh-testi-arrow.is-prev .mh-testi-oval {
  transform: translate(-50%, -50%) rotate(-30deg);
}

.mh-testi-glyph {
  width: calc(var(--t-nav-h) * 0.22);
  height: calc(var(--t-nav-h) * 0.22);
  transition: color 0.35s ease 0.14s, transform 0.45s cubic-bezier(0.76, 0, 0.24, 1);
}

.mh-testi-wipe {
  position: absolute;
  inset: -14px -30px;
  transform: translate3d(-115%, 0, 0) skewX(-18deg);
  transition: transform 0.55s cubic-bezier(0.84, 0, 0.16, 1);
  will-change: transform;
}

.mh-testi-wipe-1 { background-color: #aac2aa; transition-delay: 0s; }
.mh-testi-wipe-2 { background-color: #bce6fa; transition-delay: 0.04s; }
.mh-testi-wipe-3 { background-color: #f3bd77; transition-delay: 0.08s; }
.mh-testi-wipe-4 { background-color: #000000; transition-delay: 0.12s; }

@media (hover: hover) and (pointer: fine) {
  .mh-testi-arrow:hover .mh-testi-wipe,
  .mh-testi-arrow:focus-visible .mh-testi-wipe {
    transform: translate3d(0%, 0, 0) skewX(-18deg);
  }

  .mh-testi-arrow:hover,
  .mh-testi-arrow:focus-visible {
    color: #ffffff;
  }

  .mh-testi-arrow.is-next:hover .mh-testi-glyph {
    transform: translate3d(2px, 0, 0);
  }

  .mh-testi-arrow.is-prev:hover .mh-testi-glyph {
    transform: translate3d(-2px, 0, 0);
  }
}

@media (prefers-reduced-motion: reduce) {
  .mh-testi-reveal .mh-testi-line-1,
  .mh-testi-reveal .mh-testi-line-2 {
    animation: none !important;
  }

  .mh-testi-wipe,
  .mh-testi-arrow,
  .mh-testi-glyph {
    transition-duration: 0.01ms !important;
    transition-delay: 0ms !important;
  }
}
`
