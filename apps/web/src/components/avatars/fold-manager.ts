import {
  computeFoldPose,
  drawFoldAvatar,
  faceRigFor,
  lerpFaceRig,
  parseFoldEyes,
  parseFoldShape,
  resolveHex,
  type FaceRig,
  type FoldEyesId,
  type FoldPose,
  type FoldShapeId,
} from "./fold-math"

export interface AvatarRegistrationConfig {
  readonly shape: FoldShapeId | (string & {})
  readonly eyes: FoldEyesId | (string & {})
  readonly hoverEyes?: FoldEyesId | (string & {})
  readonly color: string
  readonly width: number
  readonly height: number
  readonly animated: boolean
  readonly sleeping: boolean
  readonly trackPointer: boolean
  readonly seed?: string | number
}

interface AvatarEntry {
  readonly canvas: HTMLCanvasElement
  readonly ctx: CanvasRenderingContext2D
  shape: FoldShapeId
  baseEyes: FoldEyesId
  hoverEyes: FoldEyesId | undefined
  cycleEyes: FoldEyesId | null
  color: string
  cssWidth: number
  cssHeight: number
  backingWidth: number
  backingHeight: number
  dpr: number
  animated: boolean
  sleeping: boolean
  trackPointer: boolean
  visible: boolean
  hovered: boolean
  phaseOffset: number
  blinkOffset: number
  currentRig: FaceRig
  targetRig: FaceRig
  targetEyes: FoldEyesId
  rigTransitioning: boolean
  gazeX: number
  gazeY: number
  tapAge: number
  squash: number
  bounceImpulse: number
  centerX: number
  centerY: number
  rectReady: boolean
}

export interface AvatarHandle {
  readonly id: number
}

const TAP_DURATION_SEC = 0.48
const FRAME_60_MS = 1000 / 60 - 1.5
const FRAME_30_MS = 1000 / 30 - 1.5
const HIGH_DENSITY_THRESHOLD = 18
const POINTER_RADIUS_PX = 280

let nextHandleId = 1
const entriesById = new Map<number, AvatarEntry>()
const entriesByElement = new Map<Element, AvatarEntry>()
const visibleEntries = new Set<AvatarEntry>()

let observer: IntersectionObserver | null = null
let reducedMotionQuery: MediaQueryList | null = null
let reducedMotion = false
let pageHidden = false
let listenersAttached = false

let rafId: number | null = null
let lastFrameMs = 0
let startTimeMs = 0

let pointerActive = false
let pointerX = 0
let pointerY = 0
let rectsDirty = true

function hashSeed(seed: string | number | undefined, fallbackId: number): number {
  const raw = seed === undefined ? String(fallbackId) : String(seed)
  let h = 2166136261
  for (let i = 0; i < raw.length; i++) {
    h ^= raw.charCodeAt(i)
    h = Math.imul(h, 16777619)
  }
  return (h >>> 0) / 4294967296
}

function defaultHoverEyes(eyes: FoldEyesId): FoldEyesId {
  switch (eyes) {
    case "sleepy":
    case "neutral":
    case "focused":
      return "curious"
    case "calm":
      return "happy"
    case "happy":
    case "thinking":
      return "excited"
    case "sad":
      return "worried"
    default:
      return "wink"
  }
}

function resolveTargetEyes(entry: AvatarEntry): FoldEyesId {
  if (entry.hovered) {
    if (entry.hoverEyes) return entry.hoverEyes
    return defaultHoverEyes(entry.cycleEyes ?? (entry.sleeping ? "sleepy" : entry.baseEyes))
  }
  if (entry.cycleEyes) return entry.cycleEyes
  return entry.sleeping ? "sleepy" : entry.baseEyes
}

function rigsClose(a: FaceRig, b: FaceRig): boolean {
  const eps = 0.002
  return (
    Math.abs(a.leftOpen - b.leftOpen) < eps &&
    Math.abs(a.rightOpen - b.rightOpen) < eps &&
    Math.abs(a.width - b.width) < eps &&
    Math.abs(a.smile - b.smile) < eps &&
    Math.abs(a.leftAngle - b.leftAngle) < eps &&
    Math.abs(a.rightAngle - b.rightAngle) < eps &&
    Math.abs(a.brow - b.brow) < eps &&
    Math.abs(a.browAngle - b.browAngle) < eps &&
    Math.abs(a.browLift - b.browLift) < eps &&
    Math.abs(a.browAsymmetry - b.browAsymmetry) < eps &&
    Math.abs(a.lookX - b.lookX) < eps &&
    Math.abs(a.lookY - b.lookY) < eps &&
    Math.abs(a.headTilt - b.headTilt) < eps &&
    Math.abs(a.bounce - b.bounce) < eps &&
    Math.abs(a.tremble - b.tremble) < eps
  )
}

function syncEntryTargetRig(entry: AvatarEntry): void {
  const nextEyes = resolveTargetEyes(entry)
  if (nextEyes !== entry.targetEyes) {
    entry.targetEyes = nextEyes
    entry.targetRig = faceRigFor(nextEyes)
    entry.rigTransitioning = !rigsClose(entry.currentRig, entry.targetRig)
  }
}

function syncCanvasBacking(entry: AvatarEntry): void {
  const dpr = typeof window === "undefined" ? 1 : Math.min(window.devicePixelRatio || 1, 2.5)
  const w = Math.max(0, entry.cssWidth)
  const h = Math.max(0, entry.cssHeight)
  const bw = Math.max(1, Math.round(w * dpr))
  const bh = Math.max(1, Math.round(h * dpr))

  if (entry.backingWidth !== bw || entry.backingHeight !== bh || entry.dpr !== dpr) {
    entry.backingWidth = bw
    entry.backingHeight = bh
    entry.dpr = dpr
    if (entry.canvas.width !== bw) entry.canvas.width = bw
    if (entry.canvas.height !== bh) entry.canvas.height = bh
  }
}

function paintEntry(entry: AvatarEntry, pose: FoldPose, rig: FaceRig): void {
  const w = entry.cssWidth
  const h = entry.cssHeight
  if (w <= 0 || h <= 0) return

  syncCanvasBacking(entry)
  const size = Math.min(w, h)
  const offsetX = (w - size) * 0.5
  const offsetY = (h - size) * 0.5
  const ctx = entry.ctx

  ctx.setTransform(entry.dpr, 0, 0, entry.dpr, 0, 0)
  ctx.clearRect(0, 0, w, h)
  if (offsetX !== 0 || offsetY !== 0) {
    ctx.translate(offsetX, offsetY)
  }

  drawFoldAvatar(ctx, size, {
    shape: entry.shape,
    eyes: entry.targetEyes,
    color: entry.color,
    pose,
    rig,
    squash: entry.squash,
    bounceImpulse: entry.bounceImpulse,
  })
}

function paintStatic(entry: AvatarEntry): void {
  entry.rigTransitioning = false
  entry.currentRig = entry.targetRig
  entry.tapAge = -1
  entry.squash = 0
  entry.bounceImpulse = 0

  const pose = computeFoldPose(0, entry.phaseOffset, {
    animated: false,
    sleeping: entry.sleeping,
    squash: 0,
    bounceImpulse: 0,
  })
  entry.gazeX = pose.gazeX
  entry.gazeY = pose.gazeY
  paintEntry(entry, pose, entry.targetRig)
}

function refreshEntryRect(entry: AvatarEntry): void {
  const rect = entry.canvas.getBoundingClientRect()
  entry.centerX = rect.left + rect.width * 0.5
  entry.centerY = rect.top + rect.height * 0.5
  entry.rectReady = true
}

function isEntryActive(entry: AvatarEntry): boolean {
  if (!entry.visible) return false
  if (entry.rigTransitioning || entry.tapAge >= 0) return true
  if (entry.animated && !entry.sleeping) return true
  return false
}

function countActiveEntries(): number {
  let count = 0
  for (const entry of visibleEntries) {
    if (isEntryActive(entry)) count++
  }
  return count
}

function stopLoop(): void {
  if (rafId !== null) {
    window.cancelAnimationFrame(rafId)
    rafId = null
  }
  lastFrameMs = 0
}

function tick(nowMs: number): void {
  rafId = null
  if (pageHidden || reducedMotion) return

  const activeCount = countActiveEntries()
  if (activeCount === 0) {
    lastFrameMs = 0
    return
  }

  const minInterval = activeCount > HIGH_DENSITY_THRESHOLD ? FRAME_30_MS : FRAME_60_MS
  if (lastFrameMs !== 0 && nowMs - lastFrameMs < minInterval) {
    rafId = window.requestAnimationFrame(tick)
    return
  }

  if (startTimeMs === 0) startTimeMs = nowMs
  const dt = lastFrameMs === 0 ? 1 / 60 : Math.min((nowMs - lastFrameMs) / 1000, 0.05)
  lastFrameMs = nowMs
  const timeSec = (nowMs - startTimeMs) / 1000

  const needRects = rectsDirty && pointerActive
  const gazeAlpha = 1 - Math.exp(-dt * 9.0)
  const rigAlpha = 1 - Math.exp(-dt * 15.0)

  let keepRunning = false

  for (const entry of visibleEntries) {
    if (!isEntryActive(entry)) continue

    if (needRects && entry.trackPointer) {
      refreshEntryRect(entry)
    }

    const animateIdle = entry.animated && !entry.sleeping
    let targetGx = 0
    let targetGy = entry.sleeping ? 0.16 : 0

    if (animateIdle) {
      const autoPose = computeFoldPose(timeSec, entry.phaseOffset, {
        animated: true,
        sleeping: false,
        blinkOffset: entry.blinkOffset,
      })
      targetGx = autoPose.gazeX
      targetGy = autoPose.gazeY

      if (pointerActive && entry.trackPointer && entry.rectReady) {
        targetGx = Math.tanh((pointerX - entry.centerX) / POINTER_RADIUS_PX) * 0.65
        targetGy = Math.tanh((pointerY - entry.centerY) / POINTER_RADIUS_PX) * 0.45
      }

      entry.gazeX += (targetGx - entry.gazeX) * gazeAlpha
      entry.gazeY += (targetGy - entry.gazeY) * gazeAlpha
    } else {
      entry.gazeX += (targetGx - entry.gazeX) * gazeAlpha
      entry.gazeY += (targetGy - entry.gazeY) * gazeAlpha
    }

    if (entry.rigTransitioning) {
      entry.currentRig = lerpFaceRig(entry.currentRig, entry.targetRig, rigAlpha)
      if (rigsClose(entry.currentRig, entry.targetRig)) {
        entry.currentRig = entry.targetRig
        entry.rigTransitioning = false
      }
    }

    if (entry.tapAge >= 0) {
      entry.tapAge += dt
      if (entry.tapAge >= TAP_DURATION_SEC) {
        entry.tapAge = -1
        entry.squash = 0
        entry.bounceImpulse = 0
      } else {
        const p = entry.tapAge / TAP_DURATION_SEC
        entry.bounceImpulse = Math.sin(p * Math.PI * 2.0) * Math.exp(-p * 5.2) * 0.9
        entry.squash = Math.cos(p * Math.PI * 2.4) * Math.exp(-p * 5.8) * 0.16
      }
    }

    const framePose = computeFoldPose(timeSec, entry.phaseOffset, {
      animated: animateIdle,
      sleeping: entry.sleeping,
      blinkOffset: entry.blinkOffset,
      gazeX: entry.gazeX,
      gazeY: entry.gazeY,
      squash: entry.squash,
      bounceImpulse: entry.bounceImpulse,
    })

    paintEntry(entry, framePose, entry.currentRig)

    if (animateIdle || entry.rigTransitioning || entry.tapAge >= 0) {
      keepRunning = true
    }
  }

  if (needRects) {
    rectsDirty = false
  }

  if (keepRunning) {
    rafId = window.requestAnimationFrame(tick)
  } else {
    lastFrameMs = 0
  }
}

function scheduleLoop(): void {
  if (typeof window === "undefined" || rafId !== null || pageHidden || reducedMotion) return
  if (countActiveEntries() === 0) return
  rafId = window.requestAnimationFrame(tick)
}

function onPointerMove(e: PointerEvent): void {
  pointerActive = true
  pointerX = e.clientX
  pointerY = e.clientY
}

function onPointerLeave(): void {
  pointerActive = false
}

function onViewportChange(): void {
  rectsDirty = true
}

function onVisibilityChange(): void {
  pageHidden = document.hidden
  if (pageHidden) {
    stopLoop()
  } else {
    rectsDirty = true
    scheduleLoop()
  }
}

function onReducedMotionChange(e: MediaQueryListEvent): void {
  reducedMotion = e.matches
  if (reducedMotion) {
    stopLoop()
    for (const entry of entriesById.values()) {
      paintStatic(entry)
    }
  } else {
    rectsDirty = true
    scheduleLoop()
  }
}

function ensureObserver(): IntersectionObserver | null {
  if (typeof window === "undefined" || typeof IntersectionObserver === "undefined") {
    return null
  }
  if (observer) return observer
  observer = new IntersectionObserver(
    (items) => {
      for (const item of items) {
        const entry = entriesByElement.get(item.target)
        if (!entry) continue
        const nowVisible = item.isIntersecting
        if (nowVisible === entry.visible) continue
        entry.visible = nowVisible
        if (nowVisible) {
          visibleEntries.add(entry)
          entry.rectReady = false
          rectsDirty = true
          if (reducedMotion || !isEntryActive(entry)) {
            paintStatic(entry)
          } else {
            scheduleLoop()
          }
        } else {
          visibleEntries.delete(entry)
        }
      }
      if (countActiveEntries() === 0) {
        stopLoop()
      }
    },
    { rootMargin: "120px" },
  )
  return observer
}

function attachGlobalListeners(): void {
  if (listenersAttached || typeof window === "undefined") return
  listenersAttached = true

  pageHidden = document.hidden
  reducedMotionQuery = window.matchMedia("(prefers-reduced-motion: reduce)")
  reducedMotion = reducedMotionQuery.matches
  reducedMotionQuery.addEventListener("change", onReducedMotionChange)

  document.addEventListener("visibilitychange", onVisibilityChange)
  document.documentElement.addEventListener("pointerleave", onPointerLeave)
  window.addEventListener("pointermove", onPointerMove, { passive: true })
  window.addEventListener("blur", onPointerLeave)
  window.addEventListener("scroll", onViewportChange, { passive: true, capture: true })
  window.addEventListener("resize", onViewportChange, { passive: true })
}

function detachGlobalListeners(): void {
  if (!listenersAttached || typeof window === "undefined") return
  listenersAttached = false

  stopLoop()

  if (observer) {
    observer.disconnect()
    observer = null
  }
  if (reducedMotionQuery) {
    reducedMotionQuery.removeEventListener("change", onReducedMotionChange)
    reducedMotionQuery = null
  }

  document.removeEventListener("visibilitychange", onVisibilityChange)
  document.documentElement.removeEventListener("pointerleave", onPointerLeave)
  window.removeEventListener("pointermove", onPointerMove)
  window.removeEventListener("blur", onPointerLeave)
  window.removeEventListener("scroll", onViewportChange, true)
  window.removeEventListener("resize", onViewportChange)

  pointerActive = false
  rectsDirty = true
  startTimeMs = 0
}

export function registerFoldAvatar(
  canvas: HTMLCanvasElement,
  config: AvatarRegistrationConfig,
): AvatarHandle | null {
  const ctx = canvas.getContext("2d")
  if (!ctx) return null

  attachGlobalListeners()

  const id = nextHandleId++
  const h1 = hashSeed(config.seed, id)
  const h2 = hashSeed(config.seed === undefined ? `b-${String(id)}` : `${String(config.seed)}:b`, id)
  const shape = parseFoldShape(config.shape)
  const baseEyes = parseFoldEyes(config.eyes)
  const hoverEyes = config.hoverEyes !== undefined ? parseFoldEyes(config.hoverEyes) : undefined
  const initialEyes = config.sleeping ? "sleepy" : baseEyes
  const initialRig = faceRigFor(initialEyes)

  const entry: AvatarEntry = {
    canvas,
    ctx,
    shape,
    baseEyes,
    hoverEyes,
    cycleEyes: null,
    color: resolveHex(config.color),
    cssWidth: config.width,
    cssHeight: config.height,
    backingWidth: 0,
    backingHeight: 0,
    dpr: 1,
    animated: config.animated,
    sleeping: config.sleeping,
    trackPointer: config.trackPointer,
    visible: typeof IntersectionObserver === "undefined",
    hovered: false,
    phaseOffset: h1 * 8.0,
    blinkOffset: h2 * 3.8,
    currentRig: initialRig,
    targetRig: initialRig,
    targetEyes: initialEyes,
    rigTransitioning: false,
    gazeX: 0,
    gazeY: config.sleeping ? 0.16 : 0,
    tapAge: -1,
    squash: 0,
    bounceImpulse: 0,
    centerX: 0,
    centerY: 0,
    rectReady: false,
  }

  entriesById.set(id, entry)
  entriesByElement.set(canvas, entry)
  if (entry.visible) {
    visibleEntries.add(entry)
  }

  // Paint one crisp frame synchronously on mount (zero blank frame / zero loader delay).
  paintStatic(entry)

  const io = ensureObserver()
  if (io) {
    io.observe(canvas)
  } else {
    scheduleLoop()
  }

  return { id }
}

function currentTimeSec(): number {
  if (startTimeMs === 0 || typeof performance === "undefined") return 0
  return Math.max(0, (performance.now() - startTimeMs) / 1000)
}

function paintCurrent(entry: AvatarEntry): void {
  paintEntry(
    entry,
    computeFoldPose(currentTimeSec(), entry.phaseOffset, {
      animated: entry.animated && !entry.sleeping,
      sleeping: entry.sleeping,
      blinkOffset: entry.blinkOffset,
      gazeX: entry.gazeX,
      gazeY: entry.gazeY,
      squash: entry.squash,
      bounceImpulse: entry.bounceImpulse,
    }),
    entry.currentRig,
  )
}

export function updateFoldAvatar(handle: AvatarHandle, config: AvatarRegistrationConfig): void {
  const entry = entriesById.get(handle.id)
  if (!entry) return

  const nextShape = parseFoldShape(config.shape)
  const nextBaseEyes = parseFoldEyes(config.eyes)
  const nextHoverEyes = config.hoverEyes !== undefined ? parseFoldEyes(config.hoverEyes) : undefined
  const nextColor = resolveHex(config.color)
  const shapeChanged = nextShape !== entry.shape
  const colorChanged = nextColor !== entry.color
  const eyesChanged = nextBaseEyes !== entry.baseEyes || config.sleeping !== entry.sleeping
  const sizeChanged = config.width !== entry.cssWidth || config.height !== entry.cssHeight
  const changed =
    shapeChanged ||
    eyesChanged ||
    nextHoverEyes !== entry.hoverEyes ||
    colorChanged ||
    sizeChanged ||
    config.animated !== entry.animated ||
    config.trackPointer !== entry.trackPointer

  if (!changed) return

  entry.shape = nextShape
  entry.baseEyes = nextBaseEyes
  if (eyesChanged) {
    entry.cycleEyes = null
  }
  entry.hoverEyes = nextHoverEyes
  entry.color = nextColor
  entry.cssWidth = config.width
  entry.cssHeight = config.height
  entry.animated = config.animated
  entry.sleeping = config.sleeping
  entry.trackPointer = config.trackPointer

  if (sizeChanged) {
    entry.rectReady = false
    rectsDirty = true
  }

  syncEntryTargetRig(entry)

  if (reducedMotion || !isEntryActive(entry)) {
    paintStatic(entry)
  } else {
    if (sizeChanged || shapeChanged || colorChanged) {
      paintCurrent(entry)
    }
    scheduleLoop()
  }
}

export function updateFoldAvatarSize(handle: AvatarHandle, width: number, height: number): void {
  const entry = entriesById.get(handle.id)
  if (!entry) return
  if (width === entry.cssWidth && height === entry.cssHeight) return

  entry.cssWidth = width
  entry.cssHeight = height
  entry.rectReady = false
  rectsDirty = true

  if (reducedMotion || !isEntryActive(entry)) {
    paintStatic(entry)
  } else {
    paintCurrent(entry)
    scheduleLoop()
  }
}

export function setFoldAvatarHovered(handle: AvatarHandle, hovered: boolean): void {
  const entry = entriesById.get(handle.id)
  if (!entry || entry.hovered === hovered) return
  entry.hovered = hovered
  syncEntryTargetRig(entry)

  if (reducedMotion) {
    paintStatic(entry)
  } else {
    scheduleLoop()
  }
}

export function triggerFoldAvatarBounce(
  handle: AvatarHandle,
  cycleExpression: readonly FoldEyesId[] | null = null,
): void {
  const entry = entriesById.get(handle.id)
  if (!entry) return

  if (cycleExpression && cycleExpression.length > 0) {
    const activeEyes = entry.cycleEyes ?? (entry.sleeping ? "sleepy" : entry.baseEyes)
    const idx = cycleExpression.indexOf(activeEyes)
    const next = cycleExpression[(idx + 1) % cycleExpression.length]
    if (next) {
      entry.cycleEyes = next
      entry.targetEyes = next
      entry.targetRig = faceRigFor(next)
      entry.rigTransitioning = true
    }
  }

  if (reducedMotion) {
    paintStatic(entry)
    return
  }

  entry.tapAge = 0
  scheduleLoop()
}

export function unregisterFoldAvatar(handle: AvatarHandle): void {
  const entry = entriesById.get(handle.id)
  if (!entry) return

  entriesById.delete(handle.id)
  entriesByElement.delete(entry.canvas)
  visibleEntries.delete(entry)
  if (observer) {
    observer.unobserve(entry.canvas)
  }

  if (entriesById.size === 0) {
    detachGlobalListeners()
  }
}
