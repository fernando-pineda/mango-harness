import { useCallback, useEffect, useMemo, useRef, useState } from "react"
import {
  computeFoldPose,
  drawFoldAvatar,
  FOLD_EYES,
  FOLD_SHAPES,
  FOLD_SWATCHES,
  type FoldEyesId,
  type FoldShapeId,
} from "@/components/avatars"
import { LoopsiiButton } from "@/components/ui/LoopsiiButton"
import { DOCS_URL, GITHUB_URL, RELEASES_URL, TESTFLIGHT_URL } from "@/data/links"
import { useLang } from "@/i18n/lang"
import { useInView, usePrefersReducedMotion } from "@/lib/motion"

interface AvatarBody {
  x: number // normalized [-0.5..0.5]
  y: number // normalized [-0.5..0.5]
  vx: number
  vy: number
  radius: number // normalized relative to dial diameter
  angle: number
  va: number
  shape: FoldShapeId
  eyes: FoldEyesId
  color: string
  seedOffset: number
}

const TARGET_TESTS = 1525
const COUNT_DURATION_MS = 1400
const DIAL_RIM = 0.452
const AVATAR_COUNT = 16

const CLOCK_TICKS = Array.from({ length: 60 }, (_, i) => {
  const angleDeg = i * 6
  const isHour = i % 5 === 0
  const rad = ((angleDeg - 90) * Math.PI) / 180
  const outer = 48.8
  const inner = isHour ? 45.8 : 47.4
  return {
    i,
    isHour,
    x1: 50 + Math.cos(rad) * outer,
    y1: 50 + Math.sin(rad) * outer,
    x2: 50 + Math.cos(rad) * inner,
    y2: 50 + Math.sin(rad) * inner,
  }
})

const CAST_EYES: readonly FoldEyesId[] = [
  "happy",
  "curious",
  "excited",
  "wink",
  "focused",
  "calm",
  "thinking",
  "shook",
  "shy",
  "happy",
  "curious",
  "wink",
  "focused",
  "excited",
  "calm",
  "neutral",
]

function createBodies(): AvatarBody[] {
  const list: AvatarBody[] = []
  for (let i = 0; i < AVATAR_COUNT; i++) {
    const row = Math.floor(i / 4)
    const col = i % 4
    const shape = FOLD_SHAPES[i % FOLD_SHAPES.length] ?? "pocket"
    const swatch = FOLD_SWATCHES[i % FOLD_SWATCHES.length]
    const eyes = CAST_EYES[i] ?? FOLD_EYES[i % FOLD_EYES.length] ?? "neutral"
    const jitterX = ((i * 37) % 11) * 0.008 - 0.04
    const jitterY = ((i * 53) % 7) * 0.006 - 0.018
    const radius = 0.068 + (i % 3) * 0.005
    list.push({
      x: (col - 1.5) * 0.145 + jitterX,
      y: 0.04 + row * 0.095 + jitterY,
      vx: (((i * 29) % 9) - 4) * 0.025,
      vy: 0,
      radius,
      angle: (((i * 19) % 13) - 6) * 0.045,
      va: 0,
      shape,
      eyes,
      color: swatch?.hex ?? "#f8c48d",
      seedOffset: i * 1.37 + 0.4,
    })
  }
  return list
}

function getStaticBodies(): AvatarBody[] {
  const bodies = createBodies()
  // Arrange in tidy semi-circular bowl at bottom of dial for reduced-motion
  const slots: readonly (readonly [number, number])[] = [
    [-0.29, 0.2], [-0.15, 0.27], [0, 0.3], [0.15, 0.27], [0.29, 0.2],
    [-0.22, 0.12], [-0.075, 0.155], [0.075, 0.155], [0.22, 0.12],
    [-0.31, 0.04], [-0.15, 0.02], [0, 0.02], [0.15, 0.02], [0.31, 0.04],
    [-0.1, -0.11], [0.1, -0.11],
  ]
  bodies.forEach((b, idx) => {
    const pt = slots[idx]
    if (pt) {
      b.x = pt[0]
      b.y = pt[1]
      b.angle = (idx % 2 === 0 ? -1 : 1) * 0.06
    }
  })
  return bodies
}

export function WaitlistSection() {
  const { t } = useLang()
  const reduced = usePrefersReducedMotion()
  const sectionRef = useRef<HTMLElement>(null)
  const dialRef = useRef<HTMLDivElement>(null)
  const canvasRef = useRef<HTMLCanvasElement>(null)
  const hourHandRef = useRef<HTMLDivElement>(null)
  const minHandRef = useRef<HTMLDivElement>(null)
  const secHandRef = useRef<HTMLDivElement>(null)
  const counterRef = useRef<HTMLSpanElement>(null)
  const countPlayedRef = useRef(false)
  const bodiesRef = useRef<AvatarBody[] | null>(null)
  const pointerRef = useRef<{ x: number; y: number; active: boolean }>({
    x: 0,
    y: 0,
    active: false,
  })
  const blastRef = useRef<((ox: number, oy: number) => void) | null>(null)
  const inView = useInView(sectionRef, "160px 0px")
  const [copied, setCopied] = useState(false)
  const copyTimerRef = useRef<number | null>(null)

  const installSnippet = useMemo(
    () =>
      t(
        "# macOS Apple Silicon .dmg or Linux x86_64\nmh status\nmh pair --qr   # Pair iPhone via Tailscale",
        "# macOS Apple Silicon .dmg o Linux x86_64\nmh status\nmh pair --qr   # Vincula iPhone vía Tailscale",
      ),
    [t],
  )

  const handleCopy = useCallback(() => {
    const text = "mh status\nmh pair --qr"
    if (navigator.clipboard as Clipboard | undefined) {
      void navigator.clipboard.writeText(text).then(() => {
        setCopied(true)
        if (copyTimerRef.current !== null) window.clearTimeout(copyTimerRef.current)
        copyTimerRef.current = window.setTimeout(() => {
          setCopied(false)
          copyTimerRef.current = null
        }, 1800)
      })
    }
  }, [])

  useEffect(() => {
    return () => {
      if (copyTimerRef.current !== null) window.clearTimeout(copyTimerRef.current)
    }
  }, [])

  // Animated 1,525+ counter when entering view (no React re-renders during tick)
  useEffect(() => {
    const el = counterRef.current
    if (!el) return
    if (reduced) {
      el.textContent = "1,525+"
      countPlayedRef.current = true
      return
    }
    if (!inView || countPlayedRef.current) return

    countPlayedRef.current = true
    const startTime = performance.now()
    let rafId = 0

    const tick = (now: number) => {
      const p = Math.min(1, (now - startTime) / COUNT_DURATION_MS)
      const eased = 1 - Math.pow(1 - p, 3)
      const current = Math.round(eased * TARGET_TESTS)
      el.textContent = `${current.toLocaleString("en-US")}${p >= 1 ? "+" : ""}`
      if (p < 1) {
        rafId = window.requestAnimationFrame(tick)
      }
    }

    rafId = window.requestAnimationFrame(tick)
    return () => {
      window.cancelAnimationFrame(rafId)
    }
  }, [inView, reduced])

  // Interactive Canvas2D Mango Clock + 16 colliding Fold Avatars
  useEffect(() => {
    const canvas = canvasRef.current
    const dial = dialRef.current
    if (!canvas || !dial) return
    const ctx = canvas.getContext("2d")
    if (!ctx) return

    if (!bodiesRef.current) {
      bodiesRef.current = reduced ? getStaticBodies() : createBodies()
    }

    let size = Math.max(180, Math.round(dial.clientWidth))
    let dpr = Math.min(window.devicePixelRatio || 1, 2)

    const resize = () => {
      size = Math.max(180, Math.round(dial.clientWidth))
      dpr = Math.min(window.devicePixelRatio || 1, 2)
      canvas.width = Math.round(size * dpr)
      canvas.height = Math.round(size * dpr)
    }
    resize()

    const drawFrame = (timeSec: number, hourDeg: number, minDeg: number, secDeg: number) => {
      if (hourHandRef.current) {
        hourHandRef.current.style.transform = `translate3d(-50%, 0, 0) rotate(${hourDeg.toFixed(2)}deg)`
      }
      if (minHandRef.current) {
        minHandRef.current.style.transform = `translate3d(-50%, 0, 0) rotate(${minDeg.toFixed(2)}deg)`
      }
      if (secHandRef.current) {
        secHandRef.current.style.transform = `translate3d(-50%, 0, 0) rotate(${secDeg.toFixed(2)}deg)`
      }

      ctx.setTransform(dpr, 0, 0, dpr, 0, 0)
      ctx.clearRect(0, 0, size, size)

      const bodies = bodiesRef.current ?? []
      const cx = size / 2
      const cy = size / 2

      for (const body of bodies) {
        const px = cx + body.x * size
        const py = cy + body.y * size
        const drawSize = body.radius * 2 * size
        const pose = computeFoldPose(timeSec, body.seedOffset, {
          animated: !reduced,
          sleeping: false,
        })
        ctx.save()
        ctx.translate(px, py)
        ctx.rotate(body.angle)
        ctx.translate(-drawSize / 2, -drawSize / 2)
        drawFoldAvatar(ctx, drawSize, {
          shape: body.shape,
          eyes: body.eyes,
          color: body.color,
          pose,
          showFace: true,
        })
        ctx.restore()
      }
    }

    // Static crisp frame under reduced motion
    if (reduced) {
      drawFrame(0, 300, 60, 150)
      const ro = new ResizeObserver(() => {
        resize()
        drawFrame(0, 300, 60, 150)
      })
      ro.observe(dial)
      return () => {
        ro.disconnect()
      }
    }

    // Pause completely at 0% CPU when offscreen
    if (!inView) return

    const ro = new ResizeObserver(resize)
    ro.observe(dial)

    blastRef.current = (ox: number, oy: number) => {
      const bodies = bodiesRef.current
      if (!bodies) return
      for (const b of bodies) {
        const dx = b.x - ox
        const dy = b.y - oy
        const dist = Math.max(0.08, Math.hypot(dx, dy))
        const force = Math.max(0.18, 0.55 - dist) * 1.4
        b.vx += (dx / dist) * force
        b.vy += (dy / dist) * force - 0.42
        b.va += (dx >= 0 ? 1 : -1) * 0.9
      }
    }

    let rafId = 0
    let lastMs = performance.now()
    let prevSecRad = 0
    let initializedHand = false

    const stepPhysics = (dtTotal: number, secRad: number) => {
      const bodies = bodiesRef.current
      if (!bodies) return
      const substeps = 2
      const dt = dtTotal / substeps
      const gravity = 0.78
      const restitution = 0.48
      const handAngVel = initializedHand ? (secRad - prevSecRad) / Math.max(dtTotal, 0.008) : 0
      prevSecRad = secRad
      initializedHand = true

      // Second hand direction vector (0 rad = up = [0, -1])
      const hx = Math.sin(secRad)
      const hy = -Math.cos(secRad)
      const ptr = pointerRef.current

      for (let step = 0; step < substeps; step++) {
        for (const b of bodies) {
          b.vy += gravity * dt
          // Pointer repulsion wake
          if (ptr.active) {
            const dx = b.x - ptr.x
            const dy = b.y - ptr.y
            const distSq = dx * dx + dy * dy
            if (distSq < 0.032 && distSq > 1e-6) {
              const dist = Math.sqrt(distSq)
              const push = ((0.18 - dist) / 0.18) * 1.4 * dt
              b.vx += (dx / dist) * push
              b.vy += (dy / dist) * push
              b.va += ((dx - dy) * 0.6) * dt
            }
          }

          // Second hand gentle scoop impulse
          const proj = b.x * hx + b.y * hy
          if (proj > 0.04 && proj < 0.42) {
            const perpX = b.x - hx * proj
            const perpY = b.y - hy * proj
            const perpDist = Math.hypot(perpX, perpY)
            if (perpDist < b.radius + 0.014) {
              const nx = -hy
              const ny = hx
              const speedPush = Math.max(0.18, Math.min(0.65, Math.abs(handAngVel) * 0.25)) * dt
              b.vx += nx * speedPush * 2.1
              b.vy += ny * speedPush * 2.1
              b.va += speedPush * 1.8
            }
          }

          // Damping & integration
          b.vx *= 0.992
          b.vy *= 0.992
          b.va *= 0.96
          b.x += b.vx * dt
          b.y += b.vy * dt
          b.angle += b.va * dt
          b.angle = Math.max(-0.55, Math.min(0.55, b.angle))

          // Circular rim constraint
          const dist = Math.hypot(b.x, b.y)
          const maxDist = DIAL_RIM - b.radius
          if (dist > maxDist && dist > 1e-6) {
            const nx = b.x / dist
            const ny = b.y / dist
            b.x = nx * maxDist
            b.y = ny * maxDist
            const vn = b.vx * nx + b.vy * ny
            if (vn > 0) {
              b.vx -= (1 + restitution) * vn * nx
              b.vy -= (1 + restitution) * vn * ny
              const tangent = -b.vx * ny + b.vy * nx
              b.va += tangent * 0.35
            }
          }
        }

        // Pairwise rigid-body circle collisions
        for (let i = 0; i < bodies.length; i++) {
          const a = bodies[i]
          if (!a) continue
          for (let j = i + 1; j < bodies.length; j++) {
            const b = bodies[j]
            if (!b) continue
            const dx = b.x - a.x
            const dy = b.y - a.y
            const minDist = a.radius + b.radius
            const distSq = dx * dx + dy * dy
            if (distSq < minDist * minDist && distSq > 1e-8) {
              const dist = Math.sqrt(distSq)
              const nx = dx / dist
              const ny = dy / dist
              const overlap = (minDist - dist) * 0.5
              a.x -= nx * overlap
              a.y -= ny * overlap
              b.x += nx * overlap
              b.y += ny * overlap

              const rvx = b.vx - a.vx
              const rvy = b.vy - a.vy
              const vn = rvx * nx + rvy * ny
              if (vn < 0) {
                const impulse = (-(1 + restitution) * vn) * 0.5
                a.vx -= impulse * nx
                a.vy -= impulse * ny
                b.vx += impulse * nx
                b.vy += impulse * ny
                const spin = (rvx * -ny + rvy * nx) * 0.14
                a.va -= spin
                b.va += spin
              }
            }
          }
        }
      }
    }

    const loop = (nowMs: number) => {
      if (document.hidden) {
        lastMs = nowMs
        rafId = window.requestAnimationFrame(loop)
        return
      }
      const dt = Math.min(0.033, Math.max(0.001, (nowMs - lastMs) / 1000))
      lastMs = nowMs

      const d = new Date()
      const seconds = d.getSeconds() + d.getMilliseconds() / 1000
      const minutes = d.getMinutes() + seconds / 60
      const hours = (d.getHours() % 12) + minutes / 60
      const secDeg = seconds * 6
      const minDeg = minutes * 6
      const hourDeg = hours * 30
      const secRad = (secDeg * Math.PI) / 180

      stepPhysics(dt, secRad)
      drawFrame(nowMs / 1000, hourDeg, minDeg, secDeg)

      rafId = window.requestAnimationFrame(loop)
    }

    rafId = window.requestAnimationFrame(loop)

    return () => {
      blastRef.current = null
      window.cancelAnimationFrame(rafId)
      ro.disconnect()
    }
  }, [inView, reduced])

  const handlePointerMove = useCallback((e: React.PointerEvent<HTMLDivElement>) => {
    const dial = dialRef.current
    if (!dial) return
    const rect = dial.getBoundingClientRect()
    pointerRef.current = {
      x: (e.clientX - rect.left) / rect.width - 0.5,
      y: (e.clientY - rect.top) / rect.height - 0.5,
      active: true,
    }
  }, [])

  const handlePointerLeave = useCallback(() => {
    pointerRef.current.active = false
  }, [])

  const handleDialClick = useCallback((e: React.MouseEvent<HTMLDivElement>) => {
    if (reduced) return
    const dial = dialRef.current
    if (!dial) return
    const rect = dial.getBoundingClientRect()
    const ox = (e.clientX - rect.left) / rect.width - 0.5
    const oy = (e.clientY - rect.top) / rect.height - 0.5
    blastRef.current?.(ox, oy)
  }, [reduced])

  return (
    <section
      ref={sectionRef}
      className="loopsii-grid-band relative z-[2] py-[calc(var(--spacing)*100)] max-[479px]:py-[calc(var(--spacing)*80)]"
    >
      <div className="loopsii-container mx-auto max-w-[2560px]">
        <div className="mx-auto flex w-full max-w-[1440px] flex-col-reverse gap-[10px] lg:flex-row lg:items-stretch lg:gap-[20px]">
          {/* Left white CTA & quick-start card */}
          <div className="flex flex-1 flex-col justify-between gap-10 rounded-[24px] bg-white p-7 sm:p-10 lg:p-11">
            <div>
              <p className="loopsii-note text-black/60">
                {t("Quick Start", "Inicio rápido")}
              </p>
              <h2 className="loopsii-h2 mt-2 max-w-[14ch] text-balance text-black">
                {t("Ready when your agents are.", "Listo cuando tus agentes lo estén.")}
              </h2>
              <p className="mt-4 max-w-[44ch] text-[15px] leading-[1.52] text-black/72 sm:text-[16px]">
                {t(
                  "Install on macOS Apple Silicon or Linux in minutes, keep every provider CLI untouched, and pair your iPhone with a single QR scan.",
                  "Instala en macOS Apple Silicon o Linux en minutos, mantén cada CLI intacto y vincula tu iPhone con un solo código QR.",
                )}
              </p>

              {/* Compact Geist Mono install snippet */}
              <div className="mt-6 overflow-hidden rounded-[18px] bg-[#f4f4f2] p-4 sm:p-5">
                <div className="mb-2 flex items-center justify-between gap-3">
                  <span className="loopsii-label text-black/45">
                    {t("Self-hosted CLI", "CLI autoalojado")}
                  </span>
                  <button
                    type="button"
                    onClick={handleCopy}
                    className="cursor-pointer rounded-full border border-black/15 bg-white px-3 py-1 font-mono text-[11px] font-medium text-black transition-colors hover:bg-black hover:text-white"
                  >
                    {copied ? t("Copied", "Copiado") : t("Copy", "Copiar")}
                  </button>
                </div>
                <pre className="m-0 overflow-x-auto font-mono text-[12px] leading-[1.65] text-black/85 sm:text-[13px]">
                  <code>{installSnippet}</code>
                </pre>
              </div>
            </div>

            <div className="flex flex-col items-start gap-4">
              <LoopsiiButton variant="reversed" href={RELEASES_URL} external>
                {t("Download Latest Release", "Descargar última versión")}
              </LoopsiiButton>

              <div className="flex flex-wrap items-center gap-4">
                <LoopsiiButton variant="default" size="sm" href={TESTFLIGHT_URL} external>
                  {t("Join iPhone TestFlight", "Unirse a TestFlight iPhone")}
                </LoopsiiButton>
                <a
                  href={GITHUB_URL}
                  target="_blank"
                  rel="noopener noreferrer"
                  className="text-[14px] font-medium text-black/75 underline decoration-black/25 underline-offset-4 transition-colors hover:text-black hover:decoration-black"
                >
                  {t("View on GitHub", "Ver en GitHub")}
                </a>
                <a
                  href={DOCS_URL}
                  target="_blank"
                  rel="noopener noreferrer"
                  className="text-[14px] font-medium text-black/60 underline decoration-black/20 underline-offset-4 transition-colors hover:text-black hover:decoration-black"
                >
                  {t("Docs", "Docs")}
                </a>
              </div>
            </div>
          </div>

          {/* Right #9ec3d5 steel card with animated counter + living Mango Clock */}
          <div className="flex flex-col justify-between gap-8 overflow-hidden rounded-[24px] bg-[#9ec3d5] p-7 sm:p-10 lg:w-[54%] lg:min-h-[680px]">
            <div className="flex flex-col gap-3 sm:flex-row sm:items-start sm:justify-between sm:gap-6">
              <div className="shrink-0">
                <span
                  ref={counterRef}
                  className="block text-[clamp(58px,7.2vw,118px)] font-bold leading-[0.86] tracking-[-0.04em] text-black tabular-nums"
                >
                  {reduced ? "1,525+" : "0"}
                </span>
              </div>
              <div className="flex max-w-[300px] flex-col gap-1.5 sm:pt-1">
                <p className="text-[19px] font-semibold leading-[1.16] tracking-[-0.02em] text-black sm:text-[23px]">
                  {t(
                    "Automated tests across Rust, Desktop & iOS",
                    "Pruebas automáticas en Rust, Escritorio e iOS",
                  )}
                </p>
                <p className="loopsii-note text-[15px] text-black/65 sm:text-[16px]">
                  {t(
                    "$0 cloud lock-in · verified every release",
                    "$0 dependencia en la nube · verificado cada versión",
                  )}
                </p>
              </div>
            </div>

            {/* Interactive Mango Clock */}
            <div
              ref={dialRef}
              onPointerMove={handlePointerMove}
              onPointerLeave={handlePointerLeave}
              onClick={handleDialClick}
              role="img"
              aria-label={t(
                "Interactive clock filled with 16 animated Mango Harness Fold avatars that bounce and react when clicked",
                "Reloj interactivo con 16 avatares Fold animados de Mango Harness que rebotan y reaccionan al hacer clic",
              )}
              className="relative mx-auto aspect-square w-full max-w-[440px] cursor-pointer overflow-hidden rounded-full border border-black bg-white select-none touch-none"
            >
              {/* Layer 1: 60 SVG tick marks */}
              <svg
                aria-hidden="true"
                viewBox="0 0 100 100"
                className="pointer-events-none absolute inset-0 h-full w-full"
              >
                {CLOCK_TICKS.map((tick) => (
                  <line
                    key={tick.i}
                    x1={tick.x1}
                    y1={tick.y1}
                    x2={tick.x2}
                    y2={tick.y2}
                    stroke="#000"
                    strokeWidth={tick.isHour ? 0.72 : 0.36}
                    strokeLinecap="round"
                  />
                ))}
              </svg>

              {/* Layer 2: Canvas2D physics simulation of 16 living Fold avatars */}
              <canvas
                ref={canvasRef}
                aria-hidden="true"
                className="pointer-events-none absolute inset-0 h-full w-full"
              />

              {/* Layer 3: Clock hands & center pivot */}
              <div
                ref={hourHandRef}
                aria-hidden="true"
                className="pointer-events-none absolute bottom-1/2 left-1/2 h-[25%] w-[6px] origin-bottom rounded-full bg-black will-change-transform"
                style={{ transform: "translate3d(-50%, 0, 0) rotate(300deg)" }}
              />
              <div
                ref={minHandRef}
                aria-hidden="true"
                className="pointer-events-none absolute bottom-1/2 left-1/2 h-[34%] w-[5px] origin-bottom rounded-full bg-black will-change-transform"
                style={{ transform: "translate3d(-50%, 0, 0) rotate(60deg)" }}
              />
              <div
                ref={secHandRef}
                aria-hidden="true"
                className="pointer-events-none absolute bottom-1/2 left-1/2 h-[42%] w-[2.5px] origin-bottom rounded-full bg-[#fa8e66] will-change-transform"
                style={{ transform: "translate3d(-50%, 0, 0) rotate(150deg)" }}
              />
              <span
                aria-hidden="true"
                className="pointer-events-none absolute top-1/2 left-1/2 size-[12px] -translate-x-1/2 -translate-y-1/2 rounded-full border-2 border-[#fa8e66] bg-black"
              />
            </div>

            <p className="text-center font-mono text-[11px] uppercase tracking-[0.06em] text-black/55">
              {reduced
                ? t("16 living Fold avatars · static reduced-motion view", "16 avatares Fold · vista sin movimiento")
                : t("Tap or hover the dial to bounce all 16 avatars", "Toca o mueve el cursor para hacer rebotar los 16 avatares")}
            </p>
          </div>
        </div>
      </div>
    </section>
  )
}
