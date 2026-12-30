import { useEffect, useMemo, useRef, useState } from "react"
import { createPortal } from "react-dom"
import {
  FOLD_EYES,
  FOLD_SHAPES,
  FOLD_SWATCHES,
  computeFoldPose,
  drawFoldAvatar,
  type FoldEyesId,
  type FoldShapeId,
} from "@/components/avatars"
import { useLang } from "@/i18n/lang"
import { ensureGsap, ScrollTrigger, usePrefersReducedMotion } from "@/lib/motion"

const ARCH_OFFSETS_EM = [0, -1.6, -3.2, -1.6, 0] as const

const EN_WORDS = ["Local-first,", "synced", "across", "every", "device"] as const
const ES_WORDS = ["Local,", "tuyo,", "vivo", "en cada", "equipo"] as const

const GRID_PASTELS = [
  "rgba(196, 240, 65, 0.11)", // acid lime
  "rgba(250, 142, 102, 0.10)", // coral
  "rgba(188, 230, 250, 0.09)", // sky
  "rgba(170, 194, 170, 0.09)", // sage
  "rgba(243, 189, 119, 0.09)", // apricot
  "rgba(180, 148, 240, 0.09)", // lavender
] as const

const FRIENDLY_EYES_POOL: readonly FoldEyesId[] = FOLD_EYES.filter(
  (eye): eye is FoldEyesId =>
    eye !== "angry" && eye !== "sad" && eye !== "worried" && eye !== "sleepy",
)

interface GridAccentTile {
  readonly col: number
  readonly row: number
  readonly color: string
  readonly phase: number
}

interface FlockMember {
  x: number
  y: number
  vx: number
  vy: number
  size: number
  shape: FoldShapeId
  eyes: FoldEyesId
  color: string
  seedOffset: number
  blinkOffset: number
  tilt: number
}

function createPrng(seed: number): () => number {
  let s = seed >>> 0
  return () => {
    s = (s * 1664525 + 1013904223) >>> 0
    return s / 0xffffffff
  }
}

function buildFlock(width: number, height: number): FlockMember[] {
  const rand = createPrng(20261230)
  const count = width >= 1024 ? 18 : width >= 640 ? 12 : 9
  const baseMin = width >= 1024 ? 64 : width >= 640 ? 54 : 44
  const baseSpan = width >= 1024 ? 68 : width >= 640 ? 46 : 36
  const swatches = FOLD_SWATCHES.filter((swatch) => swatch.id !== "obsidian")
  const members: FlockMember[] = []

  for (let i = 0; i < count; i += 1) {
    const shape = FOLD_SHAPES[i % FOLD_SHAPES.length] ?? "slender"
    const swatch = swatches[i % swatches.length] ?? { hex: "#f8c48d" }
    const eyes =
      FRIENDLY_EYES_POOL[i % FRIENDLY_EYES_POOL.length] ?? "happy"
    const size = baseMin + rand() * baseSpan

    // Distribute avatars around perimeter + lower/upper bands so backdrop feels lush behind the white card
    const angle = (i / count) * Math.PI * 2 + rand() * 0.35
    const rx = Math.max(width * 0.42, 120)
    const ry = Math.max(height * 0.42, 120)
    const radiusFactor = 0.62 + rand() * 0.42
    const cx = width / 2 + Math.cos(angle) * rx * radiusFactor
    const cy = height / 2 + Math.sin(angle) * ry * radiusFactor

    const speed = 18 + rand() * 26
    const dir = rand() * Math.PI * 2

    members.push({
      x: Math.min(Math.max(cx, size * 0.6), Math.max(size * 0.6, width - size * 0.6)),
      y: Math.min(Math.max(cy, size * 0.6), Math.max(size * 0.6, height - size * 0.6)),
      vx: Math.cos(dir) * speed,
      vy: Math.sin(dir) * speed,
      size,
      shape,
      eyes,
      color: swatch.hex,
      seedOffset: rand() * 8.0,
      blinkOffset: rand() * 3.8,
      tilt: (rand() - 0.5) * 0.14,
    })
  }

  return members
}

function buildAccentTiles(cols: number, rows: number): GridAccentTile[] {
  const rand = createPrng(987654)
  const tiles: GridAccentTile[] = []
  const total = Math.max(8, Math.min(26, Math.floor((cols * rows) * 0.08)))
  for (let i = 0; i < total; i += 1) {
    tiles.push({
      col: Math.floor(rand() * Math.max(1, cols)),
      row: Math.floor(rand() * Math.max(1, rows)),
      color: GRID_PASTELS[i % GRID_PASTELS.length] ?? GRID_PASTELS[0],
      phase: rand() * Math.PI * 2,
    })
  }
  return tiles
}

export function OutroFooterSection() {
  const { lang } = useLang()
  const prefersReducedMotion = usePrefersReducedMotion()

  const outroSectionRef = useRef<HTMLElement | null>(null)
  const outroTitleRef = useRef<HTMLDivElement | null>(null)
  const triggerRef = useRef<HTMLElement | null>(null)
  const canvasRef = useRef<HTMLCanvasElement | null>(null)

  const [footerVisible, setFooterVisible] = useState(false)
  const [isMobile, setIsMobile] = useState<boolean>(() => {
    if (typeof window === "undefined") return false
    return window.innerWidth <= 479
  })

  useEffect(() => {
    const mq = window.matchMedia("(max-width: 479px)")
    const sync = () => {
      setIsMobile(mq.matches)
    }
    sync()
    mq.addEventListener("change", sync)
    return () => {
      mq.removeEventListener("change", sync)
    }
  }, [])

  // Part A: Scroll-scrubbed wave-arch (--px: 1 -> 0)
  useEffect(() => {
    const section = outroSectionRef.current
    const titleEl = outroTitleRef.current
    if (!section || !titleEl) return

    if (prefersReducedMotion) {
      titleEl.style.setProperty("--px", "1")
      return
    }

    ensureGsap()
    titleEl.style.setProperty("--px", "1")

    const st = ScrollTrigger.create({
      trigger: section,
      start: "top bottom",
      end: "top top",
      scrub: true,
      onUpdate: (self) => {
        const px = Math.max(0, Math.min(1, 1 - self.progress))
        titleEl.style.setProperty("--px", px.toFixed(4))
      },
    })

    return () => {
      st.kill()
    }
  }, [prefersReducedMotion])

  // Track whether the transparent footer runway is in view (0% CPU when hidden)
  useEffect(() => {
    const triggerEl = triggerRef.current
    if (!triggerEl || typeof IntersectionObserver === "undefined") {
      setFooterVisible(true)
      return
    }

    const observer = new IntersectionObserver(
      (entries) => {
        const entry = entries[0]
        if (entry) {
          setFooterVisible(entry.isIntersecting)
        }
      },
      { rootMargin: "120px 0px", threshold: 0.01 },
    )

    observer.observe(triggerEl)
    return () => {
      observer.disconnect()
    }
  }, [])

  // Part B: Living Canvas2D flock of Mango Harness Fold avatars on dark-and-pastel editorial grid
  useEffect(() => {
    const canvas = canvasRef.current
    if (!canvas || !footerVisible) return

    const ctx = canvas.getContext("2d")
    if (!ctx) return

    let width = window.innerWidth
    let height = window.innerHeight
    let dpr = Math.min(window.devicePixelRatio || 1, 2)
    let cellSize = width >= 1024 ? 96 : width >= 640 ? 80 : 64
    let cols = Math.ceil(width / cellSize) + 1
    let rows = Math.ceil(height / cellSize) + 1
    let accentTiles = buildAccentTiles(cols, rows)
    let flock = buildFlock(width, height)

    const pointer = {
      active: false,
      x: width / 2,
      y: height / 2,
    }

    const resize = () => {
      width = window.innerWidth
      height = window.innerHeight
      dpr = Math.min(window.devicePixelRatio || 1, 2)
      canvas.width = Math.max(1, Math.round(width * dpr))
      canvas.height = Math.max(1, Math.round(height * dpr))
      canvas.style.width = `${String(width)}px`
      canvas.style.height = `${String(height)}px`
      cellSize = width >= 1024 ? 96 : width >= 640 ? 80 : 64
      cols = Math.ceil(width / cellSize) + 1
      rows = Math.ceil(height / cellSize) + 1
      accentTiles = buildAccentTiles(cols, rows)
      flock = buildFlock(width, height)
    }

    const drawBackdropGrid = (timeSec: number) => {
      // Deep charcoal gallery canvas
      ctx.fillStyle = "#0e0e10"
      ctx.fillRect(0, 0, width, height)

      // Subtle breathing radial glows echoing Loopsii acid-lime / coral / sky accents
      const limeGlow = ctx.createRadialGradient(
        width * 0.16,
        height * 0.22,
        10,
        width * 0.16,
        height * 0.22,
        Math.max(width, height) * 0.5,
      )
      limeGlow.addColorStop(0, "rgba(196, 240, 65, 0.11)")
      limeGlow.addColorStop(1, "rgba(196, 240, 65, 0)")
      ctx.fillStyle = limeGlow
      ctx.fillRect(0, 0, width, height)

      const coralGlow = ctx.createRadialGradient(
        width * 0.85,
        height * 0.78,
        10,
        width * 0.85,
        height * 0.78,
        Math.max(width, height) * 0.5,
      )
      coralGlow.addColorStop(0, "rgba(250, 142, 102, 0.10)")
      coralGlow.addColorStop(1, "rgba(250, 142, 102, 0)")
      ctx.fillStyle = coralGlow
      ctx.fillRect(0, 0, width, height)

      // Sparse editorial pastel cells
      for (const tile of accentTiles) {
        const pulse = prefersReducedMotion
          ? 0.78
          : 0.48 + 0.52 * (0.5 + 0.5 * Math.sin(timeSec * 0.55 + tile.phase))
        ctx.save()
        ctx.globalAlpha = pulse
        ctx.fillStyle = tile.color
        ctx.fillRect(tile.col * cellSize + 1, tile.row * cellSize + 1, cellSize - 2, cellSize - 2)
        ctx.restore()
      }

      // Crisp architectural hairline grid
      ctx.strokeStyle = "rgba(255, 255, 255, 0.065)"
      ctx.lineWidth = 1
      ctx.beginPath()
      for (let c = 0; c <= cols; c += 1) {
        const x = c * cellSize + 0.5
        ctx.moveTo(x, 0)
        ctx.lineTo(x, height)
      }
      for (let r = 0; r <= rows; r += 1) {
        const y = r * cellSize + 0.5
        ctx.moveTo(0, y)
        ctx.lineTo(width, y)
      }
      ctx.stroke()

      // Tiny registration dots at every 2nd grid intersection
      ctx.fillStyle = "rgba(255, 255, 255, 0.14)"
      for (let c = 1; c < cols; c += 2) {
        for (let r = 1; r < rows; r += 2) {
          ctx.fillRect(c * cellSize - 1, r * cellSize - 1, 3, 3)
        }
      }
    }

    const stepPhysics = (dt: number) => {
      for (let i = 0; i < flock.length; i += 1) {
        const a = flock[i]
        if (!a) continue

        // Subtle pointer repulsion wave on desktop hover
        if (pointer.active) {
          const dx = a.x - pointer.x
          const dy = a.y - pointer.y
          const dist = Math.hypot(dx, dy)
          if (dist > 1 && dist < 170) {
            const push = ((170 - dist) / 170) * 140 * dt
            a.vx += (dx / dist) * push
            a.vy += (dy / dist) * push
          }
        }

        // Soft damping so speed stays calm and playful
        const speed = Math.hypot(a.vx, a.vy)
        const minSpeed = 16
        const maxSpeed = 62
        if (speed > maxSpeed) {
          const factor = (maxSpeed / speed - 1) * Math.min(1, dt * 4) + 1
          a.vx *= factor
          a.vy *= factor
        } else if (speed > 0.01 && speed < minSpeed) {
          const boost = (minSpeed / speed - 1) * Math.min(1, dt * 2) + 1
          a.vx *= boost
          a.vy *= boost
        }

        a.x += a.vx * dt
        a.y += a.vy * dt

        const pad = a.size * 0.48
        if (a.x < pad) {
          a.x = pad
          a.vx = Math.abs(a.vx)
        } else if (a.x > width - pad) {
          a.x = width - pad
          a.vx = -Math.abs(a.vx)
        }
        if (a.y < pad) {
          a.y = pad
          a.vy = Math.abs(a.vy)
        } else if (a.y > height - pad) {
          a.y = height - pad
          a.vy = -Math.abs(a.vy)
        }
      }

      // Pairwise gentle separation + elastic bounce
      for (let i = 0; i < flock.length; i += 1) {
        const a = flock[i]
        if (!a) continue
        for (let j = i + 1; j < flock.length; j += 1) {
          const b = flock[j]
          if (!b) continue
          const dx = b.x - a.x
          const dy = b.y - a.y
          const dist = Math.hypot(dx, dy)
          const minDist = (a.size + b.size) * 0.52
          if (dist > 0.001 && dist < minDist) {
            const nx = dx / dist
            const ny = dy / dist
            const overlap = (minDist - dist) * 0.5
            a.x -= nx * overlap
            a.y -= ny * overlap
            b.x += nx * overlap
            b.y += ny * overlap

            const rvx = b.vx - a.vx
            const rvy = b.vy - a.vy
            const velAlongNormal = rvx * nx + rvy * ny
            if (velAlongNormal < 0) {
              const impulse = -0.82 * velAlongNormal
              a.vx -= impulse * nx
              a.vy -= impulse * ny
              b.vx += impulse * nx
              b.vy += impulse * ny
            }
          }
        }
      }
    }

    const drawFrame = (timeSec: number) => {
      ctx.setTransform(dpr, 0, 0, dpr, 0, 0)
      drawBackdropGrid(timeSec)

      for (const m of flock) {
        let gazeX: number | undefined
        let gazeY: number | undefined
        if (pointer.active && !prefersReducedMotion) {
          const dx = pointer.x - m.x
          const dy = pointer.y - m.y
          const maxR = 320
          const dist = Math.hypot(dx, dy)
          if (dist < maxR) {
            const falloff = 1 - dist / maxR
            gazeX = Math.max(-0.62, Math.min(0.62, (dx / maxR) * 1.15 * falloff))
            gazeY = Math.max(-0.42, Math.min(0.42, (dy / maxR) * 0.9 * falloff))
          }
        }

        const pose = prefersReducedMotion
          ? computeFoldPose(0, m.seedOffset, { animated: false })
          : computeFoldPose(timeSec, m.seedOffset, {
              animated: true,
              blinkOffset: m.blinkOffset,
              gazeX,
              gazeY,
            })

        ctx.save()
        ctx.translate(m.x, m.y)
        const velocityTilt = prefersReducedMotion ? m.tilt : m.tilt + (m.vx / 62) * 0.1
        ctx.rotate(velocityTilt)
        ctx.translate(-m.size / 2, -m.size / 2)
        drawFoldAvatar(ctx, m.size, {
          shape: m.shape,
          eyes: m.eyes,
          color: m.color,
          pose,
        })
        ctx.restore()
      }
    }

    resize()
    drawFrame(0)

    if (prefersReducedMotion) {
      const onStaticResize = () => {
        resize()
        drawFrame(0)
      }
      window.addEventListener("resize", onStaticResize, { passive: true })
      return () => {
        window.removeEventListener("resize", onStaticResize)
      }
    }

    let rafId = 0
    let running = true
    let lastTs = performance.now()
    const startTs = lastTs

    const tick = (ts: number) => {
      if (!running || document.hidden) {
        rafId = 0
        return
      }
      const dt = Math.min(0.05, Math.max(0.001, (ts - lastTs) / 1000))
      lastTs = ts
      const timeSec = (ts - startTs) / 1000
      stepPhysics(dt)
      drawFrame(timeSec)
      rafId = requestAnimationFrame(tick)
    }

    const startLoop = () => {
      if (running && rafId === 0 && !document.hidden) {
        lastTs = performance.now()
        rafId = requestAnimationFrame(tick)
      }
    }

    const onVisibility = () => {
      if (document.hidden) {
        if (rafId !== 0) {
          cancelAnimationFrame(rafId)
          rafId = 0
        }
      } else {
        startLoop()
      }
    }

    const onPointerMove = (event: PointerEvent) => {
      pointer.active = true
      pointer.x = event.clientX
      pointer.y = event.clientY
    }

    const onPointerLeave = () => {
      pointer.active = false
    }

    const onResize = () => {
      resize()
      drawFrame((performance.now() - startTs) / 1000)
    }

    startLoop()

    window.addEventListener("resize", onResize, { passive: true })
    document.addEventListener("visibilitychange", onVisibility)
    window.addEventListener("pointermove", onPointerMove, { passive: true })
    document.documentElement.addEventListener("pointerleave", onPointerLeave)

    return () => {
      running = false
      if (rafId !== 0) {
        cancelAnimationFrame(rafId)
      }
      window.removeEventListener("resize", onResize)
      document.removeEventListener("visibilitychange", onVisibility)
      window.removeEventListener("pointermove", onPointerMove)
      document.documentElement.removeEventListener("pointerleave", onPointerLeave)
    }
  }, [footerVisible, prefersReducedMotion])

  const words = lang === "es" ? ES_WORDS : EN_WORDS
  const fullPhrase = useMemo(() => words.join(" "), [words])

  const backdrop =
    typeof document !== "undefined"
      ? createPortal(
          <div
            aria-hidden="true"
            className="canvas_parent pointer-events-none fixed inset-0 z-0 h-[100lvh] w-full overflow-hidden bg-[#0e0e10]"
            style={{
              opacity: footerVisible ? 1 : 0,
              visibility: footerVisible ? "visible" : "hidden",
              transition: prefersReducedMotion ? "none" : "opacity 280ms ease",
            }}
          >
            <canvas ref={canvasRef} className="block h-full w-full" />
          </div>,
          document.body,
        )
      : null

  return (
    <>
      {/* Part A: Giant scroll-scrubbed wave-arch outro */}
      <section
        ref={outroSectionRef}
        data-nav-stay
        className="outro relative z-[2] overflow-x-clip bg-[#f0f0f0] pb-[clamp(64px,calc(var(--spacing)*100),110px)]"
      >
        <div className="loopsii-container">
          <h2 className="sr-only">{fullPhrase}</h2>
          <div
            ref={outroTitleRef}
            aria-hidden="true"
            className="outro_title w-full pt-[3.6em] font-sans font-semibold leading-[0.9] tracking-[-0.03em] text-black"
            style={
              {
                "--px": 1,
                "--wave": isMobile ? 0.36 : 1,
                fontSize: "clamp(17.5px, 4.6vw, 118px)",
              } as React.CSSProperties
            }
          >
            <div className="outro_line flex w-full items-baseline justify-between whitespace-nowrap">
              {words.map((word, idx) => {
                const offset = ARCH_OFFSETS_EM[idx] ?? 0
                return (
                  <div
                    key={`${lang}-${word}`}
                    className="will-change-transform"
                    style={
                      offset === 0
                        ? undefined
                        : {
                            transform: `translate3d(0, calc(var(--px, 1) * var(--wave, 1) * ${String(offset)}em), 0)`,
                          }
                    }
                  >
                    {word}
                  </div>
                )
              })}
            </div>
          </div>
        </div>
      </section>

      {/* Part B: Transparent 100lvh scroll runway that reveals the fixed living-avatar backdrop */}
      <section
        ref={triggerRef}
        data-footer-trigger
        aria-label={
          lang === "es"
            ? "Acciones finales de Mango Harness"
            : "Mango Harness footer actions"
        }
        className="pointer-events-none relative z-[2] min-h-[100lvh] w-full bg-transparent"
      />

      {backdrop}
    </>
  )
}
