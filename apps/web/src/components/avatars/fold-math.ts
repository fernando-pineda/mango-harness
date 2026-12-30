export type FoldShapeId =
  | "slender"
  | "pocket"
  | "petal"
  | "flower"
  | "star"
  | "heart"
  | "cloud"
  | "diamond"
  | "escudo"

export type FoldShapeInput =
  | FoldShapeId
  | "bean"
  | "squircle"
  | "pebble"
  | "diamante"
  | "shield"

export type FoldEyesId =
  | "neutral"
  | "happy"
  | "angry"
  | "thinking"
  | "shook"
  | "curious"
  | "wink"
  | "sleepy"
  | "sad"
  | "worried"
  | "skeptical"
  | "focused"
  | "excited"
  | "calm"
  | "shy"
  | "confused"

export interface FoldSwatch {
  readonly id: string
  readonly label: string
  readonly labelEs: string
  readonly hex: string
}

export interface FoldPose {
  readonly phase: number
  readonly blink: number
  readonly gazeX: number
  readonly gazeY: number
  readonly animated: boolean
  readonly sleeping: boolean
  readonly squash: number
  readonly bounceImpulse: number
}

export interface FaceRig {
  readonly leftOpen: number
  readonly rightOpen: number
  readonly width: number
  readonly smile: number
  readonly leftAngle: number
  readonly rightAngle: number
  readonly brow: number
  readonly browAngle: number
  readonly browLift: number
  readonly browAsymmetry: number
  readonly lookX: number
  readonly lookY: number
  readonly headTilt: number
  readonly bounce: number
  readonly tremble: number
  readonly blink: number
}

export interface ComputeFoldPoseOptions {
  readonly animated?: boolean
  readonly sleeping?: boolean
  readonly blinkOffset?: number
  readonly gazeX?: number
  readonly gazeY?: number
  readonly squash?: number
  readonly bounceImpulse?: number
}

export interface DrawFoldAvatarOptions {
  readonly shape: FoldShapeId | (string & {})
  readonly eyes: FoldEyesId | (string & {})
  readonly color: string
  readonly pose?: FoldPose
  readonly rig?: FaceRig
  readonly showFace?: boolean
  readonly squash?: number
  readonly bounceImpulse?: number
}

export const DEFAULT_HEX = "#f8c48d"

export const FOLD_SHAPES: readonly FoldShapeId[] = [
  "slender",
  "pocket",
  "petal",
  "flower",
  "star",
  "heart",
  "cloud",
  "diamond",
  "escudo",
]

export const FOLD_EYES: readonly FoldEyesId[] = [
  "neutral",
  "happy",
  "angry",
  "thinking",
  "shook",
  "curious",
  "wink",
  "sleepy",
  "sad",
  "worried",
  "skeptical",
  "focused",
  "excited",
  "calm",
  "shy",
  "confused",
]

export const FOLD_SWATCHES: readonly FoldSwatch[] = [
  { id: "obsidian", label: "Obsidian", labelEs: "Obsidiana", hex: "#18181b" },
  { id: "blue", label: "Periwinkle blue", labelEs: "Azul bígaro", hex: "#8fb3f5" },
  { id: "teal", label: "Mint", labelEs: "Menta", hex: "#a3e0df" },
  { id: "violet", label: "Lavender", labelEs: "Lavanda", hex: "#b494f0" },
  { id: "pink", label: "Pastel pink", labelEs: "Rosa pastel", hex: "#f094d0" },
  { id: "red", label: "Coral red", labelEs: "Rojo coral", hex: "#f29191" },
  { id: "orange", label: "Peach", labelEs: "Durazno", hex: "#f8c48d" },
  { id: "tangerine", label: "Tangerine", labelEs: "Mandarina", hex: "#f97316" },
  { id: "cyan", label: "Sky blue", labelEs: "Celeste", hex: "#91dcf2" },
  { id: "lime", label: "Soft lime", labelEs: "Lima suave", hex: "#d4ed95" },
  { id: "green", label: "Sage green", labelEs: "Verde salvia", hex: "#a2e2bc" },
]

export const STATIC_AWAKE_POSE: FoldPose = {
  phase: 0,
  blink: 1,
  gazeX: 0,
  gazeY: 0,
  animated: false,
  sleeping: false,
  squash: 0,
  bounceImpulse: 0,
}

export const STATIC_SLEEPING_POSE: FoldPose = {
  phase: 0,
  blink: 0.22,
  gazeX: 0,
  gazeY: 0.16,
  animated: false,
  sleeping: true,
  squash: 0,
  bounceImpulse: 0,
}

const TAU = Math.PI * 2
const HALF_PI = Math.PI * 0.5
const FOLD_DEPTH = 15.0
const BASE_DEPTH = (FOLD_DEPTH - 45.0) * 0.35 // -10.5
const CONTOUR_STEPS = 72
const HEX_PATTERN = /^#[0-9a-f]{6}$/i

function clamp(v: number, lo: number, hi: number): number {
  return v < lo ? lo : v > hi ? hi : v
}

export function parseFoldShape(raw: string): FoldShapeId {
  switch (raw.trim().toLowerCase()) {
    case "slender":
    case "bean":
      return "slender"
    case "pocket":
    case "squircle":
      return "pocket"
    case "petal":
    case "pebble":
      return "petal"
    case "flower":
      return "flower"
    case "star":
      return "star"
    case "heart":
      return "heart"
    case "cloud":
      return "cloud"
    case "diamond":
    case "diamante":
      return "diamond"
    case "escudo":
    case "shield":
      return "escudo"
    default:
      return "slender"
  }
}

export function parseFoldEyes(raw: string): FoldEyesId {
  switch (raw.trim().toLowerCase()) {
    case "neutral":
      return "neutral"
    case "happy":
    case "feliz":
      return "happy"
    case "angry":
    case "enojado":
      return "angry"
    case "thinking":
    case "dudoso":
      return "thinking"
    case "shook":
    case "sorprendido":
      return "shook"
    case "curious":
    case "curioso":
      return "curious"
    case "wink":
    case "guino":
      return "wink"
    case "sleepy":
      return "sleepy"
    case "sad":
    case "triste":
      return "sad"
    case "worried":
    case "preocupado":
      return "worried"
    case "skeptical":
    case "esceptico":
    case "sospecha":
      return "skeptical"
    case "focused":
    case "serio":
      return "focused"
    case "excited":
      return "excited"
    case "calm":
    case "calma":
      return "calm"
    case "shy":
    case "inclinado":
      return "shy"
    case "confused":
    case "confundido":
      return "confused"
    default:
      return "neutral"
  }
}

export function effectiveBotEyes(rawExpression: string, working: boolean): FoldEyesId {
  if (!working) return "sleepy"
  const parsed = parseFoldEyes(rawExpression)
  return parsed === "sleepy" ? "neutral" : parsed
}

export function resolveHex(raw: string): string {
  const trimmed = raw.trim()
  if (HEX_PATTERN.test(trimmed)) return trimmed.toLowerCase()
  switch (trimmed.toLowerCase()) {
    case "obsidian":
    case "obsidiana":
      return "#18181b"
    case "azul":
    case "blue":
      return "#8fb3f5"
    case "menta":
    case "teal":
      return "#a3e0df"
    case "lavanda":
    case "violet":
    case "custom":
      return "#b494f0"
    case "rosa":
    case "pink":
      return "#f094d0"
    case "coral":
    case "red":
      return "#f29191"
    case "durazno":
    case "orange":
    case "":
      return "#f8c48d"
    case "tangerine":
    case "mandarina":
      return "#f97316"
    case "celeste":
    case "cyan":
      return "#91dcf2"
    case "lima":
    case "lime":
      return "#d4ed95"
    case "salvia":
    case "green":
      return "#a2e2bc"
    default:
      return DEFAULT_HEX
  }
}

export function hexToHsl(raw: string): readonly [number, number, number] {
  const hex = resolveHex(raw)
  const value = Number.parseInt(hex.slice(1), 16)
  const safe = Number.isFinite(value) ? value : 0xf8c48d
  const r = ((safe >> 16) & 0xff) / 255.0
  const g = ((safe >> 8) & 0xff) / 255.0
  const b = (safe & 0xff) / 255.0

  const hi = Math.max(r, g, b)
  const lo = Math.min(r, g, b)
  const delta = hi - lo
  const l = (hi + lo) * 0.5

  let h: number
  if (delta <= 1e-6) {
    h = 0
  } else if (Math.abs(hi - r) < 1e-6) {
    h = (((g - b) / delta) % 6) * 60
  } else if (Math.abs(hi - g) < 1e-6) {
    h = ((b - r) / delta + 2) * 60
  } else {
    h = ((r - g) / delta + 4) * 60
  }

  const s = delta <= 1e-6 ? 0 : delta / (1 - Math.abs(2 * l - 1))
  const hue = h < 0 ? h + 360 : h
  return [hue, s * 100, l * 100]
}

export function hslString(h: number, sPct: number, lPct: number, alpha = 1): string {
  const hue = ((h % 360) + 360) % 360
  const s = clamp(sPct, 0, 100)
  const l = clamp(lPct, 0, 100)
  const a = clamp(alpha, 0, 1)
  if (a >= 1) {
    return `hsl(${hue.toFixed(2)}, ${s.toFixed(2)}%, ${l.toFixed(2)}%)`
  }
  return `hsla(${hue.toFixed(2)}, ${s.toFixed(2)}%, ${l.toFixed(2)}%, ${a.toFixed(4)})`
}

const NEUTRAL_RIG: FaceRig = {
  leftOpen: 1.0,
  rightOpen: 1.0,
  width: 0.45,
  smile: 0.0,
  leftAngle: -0.08,
  rightAngle: -0.08,
  brow: 0.0,
  browAngle: 0.0,
  browLift: 0.0,
  browAsymmetry: 0.0,
  lookX: 0.0,
  lookY: 0.0,
  headTilt: 0.0,
  bounce: 0.0,
  tremble: 0.0,
  blink: 1.0,
}

const RAW_RIGS: Readonly<Record<FoldEyesId, Partial<FaceRig>>> = {
  neutral: {},
  happy: { leftOpen: 0.75, rightOpen: 0.75, width: 0.53, smile: 1.0, bounce: 1.0 },
  angry: {
    leftOpen: 0.45,
    rightOpen: 0.45,
    width: 0.52,
    leftAngle: 0.35,
    rightAngle: -0.35,
    brow: 1.0,
    browAngle: 0.45,
    browLift: -2.0,
    lookY: 2.0,
    headTilt: -0.07,
  },
  thinking: {
    leftOpen: 0.7,
    rightOpen: 0.42,
    brow: 0.9,
    browAngle: -0.1,
    browLift: 2.0,
    browAsymmetry: 6.0,
    lookX: 8.0,
    lookY: -9.0,
    headTilt: 0.15,
  },
  shook: {
    leftOpen: 1.55,
    rightOpen: 1.55,
    width: 0.57,
    brow: 1.0,
    browAngle: -0.15,
    browLift: 11.0,
    lookY: -2.0,
    tremble: 1.0,
  },
  curious: {
    leftOpen: 1.15,
    rightOpen: 0.68,
    brow: 0.8,
    browLift: 4.0,
    browAsymmetry: 8.0,
    lookX: 4.0,
    lookY: -3.0,
    headTilt: -0.13,
  },
  wink: {
    leftOpen: 1.0,
    rightOpen: 0.08,
    width: 0.45,
    rightAngle: -0.13,
    headTilt: -0.1,
    bounce: 0.3,
  },
  sleepy: {
    leftOpen: 0.18,
    rightOpen: 0.18,
    width: 0.55,
    leftAngle: 0.08,
    rightAngle: -0.08,
    lookY: 5.0,
    headTilt: 0.12,
  },
  sad: {
    leftOpen: 0.48,
    rightOpen: 0.48,
    width: 0.48,
    leftAngle: -0.28,
    rightAngle: 0.28,
    brow: 0.85,
    browAngle: -0.65,
    browLift: -1.0,
    lookY: 7.0,
    headTilt: 0.07,
  },
  worried: {
    leftOpen: 1.1,
    rightOpen: 1.1,
    width: 0.34,
    brow: 1.0,
    browAngle: -0.85,
    browLift: 5.0,
    lookY: -3.0,
    tremble: 0.18,
  },
  skeptical: {
    leftOpen: 0.16,
    rightOpen: 0.65,
    width: 0.6,
    brow: 0.8,
    browAngle: 0.06,
    browLift: 1.0,
    browAsymmetry: -12.0,
    lookX: -5.0,
    headTilt: 0.1,
  },
  focused: {
    leftOpen: 0.32,
    rightOpen: 0.32,
    width: 0.68,
    leftAngle: 0.12,
    rightAngle: -0.12,
    brow: 0.4,
    browAngle: 0.15,
    browLift: -4.0,
    lookY: 1.0,
  },
  excited: {
    leftOpen: 1.3,
    rightOpen: 1.3,
    width: 0.68,
    smile: 1.0,
    brow: 0.65,
    browLift: 8.0,
    bounce: 1.3,
  },
  calm: {
    leftOpen: 0.25,
    rightOpen: 0.25,
    width: 0.62,
    smile: 1.0,
    leftAngle: -0.1,
    rightAngle: 0.1,
    headTilt: -0.04,
  },
  shy: {
    leftOpen: 0.6,
    rightOpen: 0.6,
    width: 0.3,
    leftAngle: -0.3,
    rightAngle: 0.3,
    lookX: -4.0,
    lookY: 10.0,
    headTilt: -0.18,
  },
  confused: {
    leftOpen: 0.45,
    rightOpen: 1.3,
    width: 0.5,
    leftAngle: -0.2,
    rightAngle: 0.14,
    brow: 0.9,
    browAngle: -0.25,
    browLift: 3.0,
    browAsymmetry: -10.0,
    lookX: -4.0,
    headTilt: 0.2,
  },
}

const DEFAULT_RIG_CACHE = new Map<FoldEyesId, FaceRig>()

export function lerpFaceRig(a: FaceRig, b: FaceRig, t: number): FaceRig {
  return {
    leftOpen: a.leftOpen + (b.leftOpen - a.leftOpen) * t,
    rightOpen: a.rightOpen + (b.rightOpen - a.rightOpen) * t,
    width: a.width + (b.width - a.width) * t,
    smile: a.smile + (b.smile - a.smile) * t,
    leftAngle: a.leftAngle + (b.leftAngle - a.leftAngle) * t,
    rightAngle: a.rightAngle + (b.rightAngle - a.rightAngle) * t,
    brow: a.brow + (b.brow - a.brow) * t,
    browAngle: a.browAngle + (b.browAngle - a.browAngle) * t,
    browLift: a.browLift + (b.browLift - a.browLift) * t,
    browAsymmetry: a.browAsymmetry + (b.browAsymmetry - a.browAsymmetry) * t,
    lookX: a.lookX + (b.lookX - a.lookX) * t,
    lookY: a.lookY + (b.lookY - a.lookY) * t,
    headTilt: a.headTilt + (b.headTilt - a.headTilt) * t,
    bounce: a.bounce + (b.bounce - a.bounce) * t,
    tremble: a.tremble + (b.tremble - a.tremble) * t,
    blink: a.blink + (b.blink - a.blink) * t,
  }
}

export function faceRigFor(eyes: FoldEyesId, strength = 0.85): FaceRig {
  if (strength === 0.85) {
    const cached = DEFAULT_RIG_CACHE.get(eyes)
    if (cached) return cached
  }
  const overrides = RAW_RIGS[eyes]
  const target: FaceRig = {
    leftOpen: overrides.leftOpen ?? NEUTRAL_RIG.leftOpen,
    rightOpen: overrides.rightOpen ?? NEUTRAL_RIG.rightOpen,
    width: overrides.width ?? NEUTRAL_RIG.width,
    smile: overrides.smile ?? NEUTRAL_RIG.smile,
    leftAngle: overrides.leftAngle ?? NEUTRAL_RIG.leftAngle,
    rightAngle: overrides.rightAngle ?? NEUTRAL_RIG.rightAngle,
    brow: overrides.brow ?? NEUTRAL_RIG.brow,
    browAngle: overrides.browAngle ?? NEUTRAL_RIG.browAngle,
    browLift: overrides.browLift ?? NEUTRAL_RIG.browLift,
    browAsymmetry: overrides.browAsymmetry ?? NEUTRAL_RIG.browAsymmetry,
    lookX: overrides.lookX ?? NEUTRAL_RIG.lookX,
    lookY: overrides.lookY ?? NEUTRAL_RIG.lookY,
    headTilt: overrides.headTilt ?? NEUTRAL_RIG.headTilt,
    bounce: overrides.bounce ?? NEUTRAL_RIG.bounce,
    tremble: overrides.tremble ?? NEUTRAL_RIG.tremble,
    blink: 1.0,
  }
  const rig = lerpFaceRig(NEUTRAL_RIG, target, strength)
  if (strength === 0.85) {
    DEFAULT_RIG_CACHE.set(eyes, rig)
  }
  return rig
}

export function computeFoldPose(
  timeSec: number,
  seedOffset = 0,
  opts?: ComputeFoldPoseOptions,
): FoldPose {
  const squash = opts?.squash ?? 0
  const bounceImpulse = opts?.bounceImpulse ?? 0

  if (opts?.sleeping) {
    return {
      phase: 0,
      blink: 0.22,
      gazeX: opts.gazeX ?? 0,
      gazeY: opts.gazeY ?? 0.16,
      animated: false,
      sleeping: true,
      squash,
      bounceImpulse,
    }
  }

  if (opts?.animated === false) {
    return {
      phase: 0,
      blink: 1,
      gazeX: opts.gazeX ?? 0,
      gazeY: opts.gazeY ?? 0,
      animated: false,
      sleeping: false,
      squash,
      bounceImpulse,
    }
  }

  const phaseRaw = ((timeSec + seedOffset) * TAU) / 8.0
  const phase = ((phaseRaw % TAU) + TAU) % TAU
  const blinkOffset = opts?.blinkOffset ?? seedOffset * 0.475
  const cycleRaw = (timeSec + blinkOffset) % 3.8
  const cycle = cycleRaw < 0 ? cycleRaw + 3.8 : cycleRaw
  const blink =
    cycle < 0.16 ? 1.0 - Math.pow(Math.sin((cycle / 0.16) * Math.PI), 1.4) * 0.92 : 1.0

  const autoGx =
    Math.sin(timeSec * 0.55 + seedOffset) * 0.48 +
    Math.cos(timeSec * 0.23 + 1.1 + seedOffset) * 0.22
  const autoGy =
    Math.sin(timeSec * 0.41 + 0.7 + seedOffset) * 0.32 +
    Math.cos(timeSec * 0.19 + seedOffset) * 0.14

  return {
    phase,
    blink,
    gazeX: clamp(opts?.gazeX ?? autoGx, -0.65, 0.65),
    gazeY: clamp(opts?.gazeY ?? autoGy, -0.45, 0.45),
    animated: true,
    sleeping: false,
    squash,
    bounceImpulse,
  }
}

interface Mat2 {
  readonly a: number
  readonly b: number
  readonly c: number
  readonly d: number
  readonly e: number
  readonly f: number
}

function mulMat(lhs: Mat2, rhs: Mat2): Mat2 {
  return {
    a: lhs.a * rhs.a + lhs.c * rhs.b,
    b: lhs.b * rhs.a + lhs.d * rhs.b,
    c: lhs.a * rhs.c + lhs.c * rhs.d,
    d: lhs.b * rhs.c + lhs.d * rhs.d,
    e: lhs.a * rhs.e + lhs.c * rhs.f + lhs.e,
    f: lhs.b * rhs.e + lhs.d * rhs.f + lhs.f,
  }
}

function translateMat(tx: number, ty: number): Mat2 {
  return { a: 1, b: 0, c: 0, d: 1, e: tx, f: ty }
}

function scaleMat(sx: number, sy: number): Mat2 {
  return { a: sx, b: 0, c: 0, d: sy, e: 0, f: 0 }
}

function rotateMat(rad: number): Mat2 {
  const s = Math.sin(rad)
  const c = Math.cos(rad)
  return { a: c, b: s, c: -s, d: c, e: 0, f: 0 }
}

type Pt2 = readonly [number, number]
type Curve6 = readonly [number, number, number, number, number, number]

const HEART_START: Pt2 = [0, -46]
const HEART_CURVES: readonly Curve6[] = [
  [12, -46, 16, -73, 43, -73],
  [86, -73, 96, -29, 76, 2],
  [59, 34, 28, 64, 10, 78],
  [4, 84, -4, 84, -10, 78],
  [-28, 64, -59, 34, -76, 2],
  [-96, -29, -86, -73, -43, -73],
  [-16, -73, -12, -46, 0, -46],
]

const CLOUD_START: Pt2 = [0, -75]
const CLOUD_CURVES: readonly Curve6[] = [
  [25, -75, 42, -54, 44, -32],
  [70, -45, 93, -23, 92, 0],
  [105, 30, 81, 62, 55, 62],
  [21, 64, -19, 64, -54, 62],
  [-84, 62, -100, 40, -96, 13],
  [-94, -10, -76, -24, -55, -23],
  [-59, -49, -35, -66, -15, -58],
  [-12, -68, -8, -75, 0, -75],
]

const DIAMOND_START: Pt2 = [0, -88]
const DIAMOND_CURVES: readonly Curve6[] = [
  [8, -88, 14, -77, 24, -66],
  [42, -46, 61, -25, 76, -10],
  [84, -2, 84, 2, 76, 10],
  [61, 25, 42, 46, 24, 66],
  [14, 77, 8, 88, 0, 88],
  [-8, 88, -14, 77, -24, 66],
  [-42, 46, -61, 25, -76, 10],
  [-84, 2, -84, -2, -76, -10],
  [-61, -25, -42, -46, -24, -66],
  [-14, -77, -8, -88, 0, -88],
]

const ESCUDO_START: Pt2 = [0, -86]
const ESCUDO_CURVES: readonly Curve6[] = [
  [7, -86, 16, -74, 33, -67],
  [48, -60, 63, -56, 73, -54],
  [80, -53, 81, -49, 81, -41],
  [81, -26, 81, -7, 80, 10],
  [79, 42, 51, 60, 10, 84],
  [4, 88, -4, 88, -10, 84],
  [-51, 60, -79, 42, -80, 10],
  [-81, -7, -81, -26, -81, -41],
  [-81, -49, -80, -53, -73, -54],
  [-63, -56, -48, -60, -33, -67],
  [-16, -74, -7, -86, 0, -86],
]

type ShapedId = "flower" | "star" | "heart" | "cloud" | "diamond" | "escudo"

interface PrecomputedContour {
  readonly xs: Float64Array
  readonly ys: Float64Array
  readonly fxs: Float64Array
  readonly fys: Float64Array
}

interface PrecomputedShape {
  readonly full: PrecomputedContour
  readonly crease: PrecomputedContour
}

function paperSymbolPoint(start: Pt2, curves: readonly Curve6[], angle: number): Pt2 {
  const rawTurn = (angle + HALF_PI) / TAU
  const turn = ((rawTurn % 1) + 1) % 1
  const pos = turn * curves.length
  const index = Math.min(Math.floor(pos), curves.length - 1)
  const curve = curves[index]
  if (!curve) return start
  const prevCurve = index > 0 ? curves[index - 1] : undefined
  const sx = prevCurve ? prevCurve[4] : start[0]
  const sy = prevCurve ? prevCurve[5] : start[1]
  const t = pos - index
  const u = 1 - t
  const u2 = u * u
  const t2 = t * t
  return [
    u2 * u * sx + 3 * u2 * t * curve[0] + 3 * u * t2 * curve[2] + t2 * t * curve[4],
    u2 * u * sy + 3 * u2 * t * curve[1] + 3 * u * t2 * curve[3] + t2 * t * curve[5],
  ]
}

function buildContour(shape: ShapedId, start: number, end: number): PrecomputedContour {
  const count = CONTOUR_STEPS + 1
  const xs = new Float64Array(count)
  const ys = new Float64Array(count)
  const fxs = new Float64Array(count)
  const fys = new Float64Array(count)

  let symbolStart: Pt2 | undefined
  let symbolCurves: readonly Curve6[] | undefined
  if (shape === "heart") {
    symbolStart = HEART_START
    symbolCurves = HEART_CURVES
  } else if (shape === "cloud") {
    symbolStart = CLOUD_START
    symbolCurves = CLOUD_CURVES
  } else if (shape === "diamond") {
    symbolStart = DIAMOND_START
    symbolCurves = DIAMOND_CURVES
  } else if (shape === "escudo") {
    symbolStart = ESCUDO_START
    symbolCurves = ESCUDO_CURVES
  }

  for (let i = 0; i <= CONTOUR_STEPS; i++) {
    const a = start + (end - start) * (i / CONTOUR_STEPS)
    let x: number
    let y: number
    let bearing: number
    if (symbolStart && symbolCurves) {
      ;[x, y] = paperSymbolPoint(symbolStart, symbolCurves, a)
      bearing = Math.atan2(y, x)
    } else {
      const isFlower = shape === "flower"
      const petals = isFlower ? 6.0 : 5.0
      const wave = Math.cos(petals * (a + HALF_PI))
      const r = isFlower
        ? 58.0 + 28.0 * Math.sqrt(0.08 + 0.92 * (wave + 1.0) * 0.5)
        : 73.0 + 17.0 * wave
      x = r * Math.cos(a)
      y = r * Math.sin(a)
      bearing = a
    }
    const edge = Math.max(Math.cos(bearing - 0.3), 0.0)
    const edge2 = edge * edge
    xs[i] = x
    ys[i] = y
    fxs[i] = edge2 * Math.cos(bearing)
    fys[i] = edge2 * 0.45 * Math.sin(bearing)
  }

  return { xs, ys, fxs, fys }
}

const PRECOMPUTED_SHAPES: Readonly<Record<ShapedId, PrecomputedShape>> = {
  flower: {
    full: buildContour("flower", -HALF_PI, Math.PI * 1.5),
    crease: buildContour("flower", -0.65, 1.3),
  },
  star: {
    full: buildContour("star", -HALF_PI, Math.PI * 1.5),
    crease: buildContour("star", -0.65, 1.3),
  },
  heart: {
    full: buildContour("heart", -HALF_PI, Math.PI * 1.5),
    crease: buildContour("heart", -0.65, 1.3),
  },
  cloud: {
    full: buildContour("cloud", -HALF_PI, Math.PI * 1.5),
    crease: buildContour("cloud", -0.65, 1.3),
  },
  diamond: {
    full: buildContour("diamond", -HALF_PI, Math.PI * 1.5),
    crease: buildContour("diamond", -0.65, 1.3),
  },
  escudo: {
    full: buildContour("escudo", -HALF_PI, Math.PI * 1.5),
    crease: buildContour("escudo", -0.65, 1.3),
  },
}

function isShapedId(shape: FoldShapeId): shape is ShapedId {
  return shape !== "slender" && shape !== "pocket" && shape !== "petal"
}

function moveToXf(
  ctx: CanvasRenderingContext2D,
  xf: Mat2,
  scale: number,
  x: number,
  y: number,
): void {
  ctx.moveTo((xf.a * x + xf.c * y + xf.e) * scale, (xf.b * x + xf.d * y + xf.f) * scale)
}

function lineToXf(
  ctx: CanvasRenderingContext2D,
  xf: Mat2,
  scale: number,
  x: number,
  y: number,
): void {
  ctx.lineTo((xf.a * x + xf.c * y + xf.e) * scale, (xf.b * x + xf.d * y + xf.f) * scale)
}

function bezierToXf(
  ctx: CanvasRenderingContext2D,
  xf: Mat2,
  scale: number,
  c1x: number,
  c1y: number,
  c2x: number,
  c2y: number,
  ex: number,
  ey: number,
): void {
  ctx.bezierCurveTo(
    (xf.a * c1x + xf.c * c1y + xf.e) * scale,
    (xf.b * c1x + xf.d * c1y + xf.f) * scale,
    (xf.a * c2x + xf.c * c2y + xf.e) * scale,
    (xf.b * c2x + xf.d * c2y + xf.f) * scale,
    (xf.a * ex + xf.c * ey + xf.e) * scale,
    (xf.b * ex + xf.d * ey + xf.f) * scale,
  )
}

function traceContourXf(
  ctx: CanvasRenderingContext2D,
  contour: PrecomputedContour,
  tuck: number,
  xf: Mat2,
  scale: number,
  closed: boolean,
): void {
  ctx.beginPath()
  const { xs, ys, fxs, fys } = contour
  const len = xs.length
  for (let i = 0; i < len; i++) {
    const x = (xs[i] ?? 0) - tuck * (fxs[i] ?? 0)
    const y = (ys[i] ?? 0) - tuck * (fys[i] ?? 0)
    if (i === 0) {
      moveToXf(ctx, xf, scale, x, y)
    } else {
      lineToXf(ctx, xf, scale, x, y)
    }
  }
  if (closed) ctx.closePath()
}

function traceShapePaths(
  ctx: CanvasRenderingContext2D,
  shape: FoldShapeId,
  curl: number,
  backXf: Mat2,
  frontXf: Mat2,
  scale: number,
  frontFill: string,
  backFill: string,
  creaseStroke: string | null,
): void {
  if (isShapedId(shape)) {
    const pre = PRECOMPUTED_SHAPES[shape]
    const tuck = 8.0 + FOLD_DEPTH * 0.16 - curl * 0.35

    traceContourXf(ctx, pre.full, 0, backXf, scale, true)
    ctx.fillStyle = backFill
    ctx.fill()

    traceContourXf(ctx, pre.full, tuck, frontXf, scale, true)
    ctx.fillStyle = frontFill
    ctx.fill()

    if (creaseStroke) {
      traceContourXf(ctx, pre.crease, tuck, frontXf, scale, false)
      ctx.strokeStyle = creaseStroke
      ctx.lineWidth = 1.4 * scale
      ctx.lineCap = "round"
      ctx.lineJoin = "round"
      ctx.stroke()
    }
    return
  }

  if (shape === "pocket") {
    const tuck = 48.0 - BASE_DEPTH * 0.6 + curl * 0.65

    ctx.beginPath()
    moveToXf(ctx, backXf, scale, -56, -68)
    bezierToXf(ctx, backXf, scale, -12, -73, 38, -73, 61, -64)
    bezierToXf(ctx, backXf, scale, 84, -56, 87, -32, 86, 1)
    bezierToXf(ctx, backXf, scale, 85, 36, 84 + curl * 0.3, 61, 63, 73)
    bezierToXf(ctx, backXf, scale, 41, 85, -12, 80, -43, 76)
    bezierToXf(ctx, backXf, scale, -75, 72, -83, 52, -83, 23)
    bezierToXf(ctx, backXf, scale, -85, -7, -84, -42, -75, -56)
    bezierToXf(ctx, backXf, scale, -71, -64, -64, -67, -56, -68)
    ctx.closePath()
    ctx.fillStyle = backFill
    ctx.fill()

    ctx.beginPath()
    moveToXf(ctx, frontXf, scale, -56, -68)
    bezierToXf(ctx, frontXf, scale, -12, -73, 38, -73, 61, -64)
    bezierToXf(ctx, frontXf, scale, 79, -57, 83, -31, 78, 0)
    bezierToXf(ctx, frontXf, scale, 75, 24, tuck - 2, 31, tuck, 48)
    bezierToXf(ctx, frontXf, scale, tuck + 2, 64, 12, 70, -40, 68)
    bezierToXf(ctx, frontXf, scale, -69, 67, -81, 53, -81, 25)
    bezierToXf(ctx, frontXf, scale, -83, -3, -84, -39, -75, -56)
    bezierToXf(ctx, frontXf, scale, -71, -64, -64, -67, -56, -68)
    ctx.closePath()
    ctx.fillStyle = frontFill
    ctx.fill()

    if (creaseStroke) {
      ctx.beginPath()
      moveToXf(ctx, frontXf, scale, 78, 0)
      bezierToXf(ctx, frontXf, scale, 75, 24, tuck - 2, 31, tuck, 48)
      bezierToXf(ctx, frontXf, scale, tuck + 2, 64, 12, 70, -40, 68)
      ctx.strokeStyle = creaseStroke
      ctx.lineWidth = 1.4 * scale
      ctx.lineCap = "round"
      ctx.stroke()
    }
    return
  }

  if (shape === "petal") {
    const tuck = 45.0 - BASE_DEPTH * 0.65 + curl * 0.7

    ctx.beginPath()
    moveToXf(ctx, backXf, scale, 10, -86)
    bezierToXf(ctx, backXf, scale, 35, -92, 71, -55, 82, -19)
    bezierToXf(ctx, backXf, scale, 94, 18, 81 + curl * 0.3, 61, 51, 79)
    bezierToXf(ctx, backXf, scale, 25, 95, -15, 90, -42, 72)
    bezierToXf(ctx, backXf, scale, -69, 54, -81, 28, -77, 6)
    bezierToXf(ctx, backXf, scale, -74, -27, -36, -75, 10, -86)
    ctx.closePath()
    ctx.fillStyle = backFill
    ctx.fill()

    ctx.beginPath()
    moveToXf(ctx, frontXf, scale, 10, -86)
    bezierToXf(ctx, frontXf, scale, 33, -91, 68, -51, 73, -20)
    bezierToXf(ctx, frontXf, scale, 80, 11, tuck - 5, 27, tuck, 47)
    bezierToXf(ctx, frontXf, scale, tuck + 3, 66, 18, 78, -15, 78)
    bezierToXf(ctx, frontXf, scale, -54, 78, -78, 52, -77, 17)
    bezierToXf(ctx, frontXf, scale, -76, -19, -38, -74, 10, -86)
    ctx.closePath()
    ctx.fillStyle = frontFill
    ctx.fill()

    if (creaseStroke) {
      ctx.beginPath()
      moveToXf(ctx, frontXf, scale, 73, -20)
      bezierToXf(ctx, frontXf, scale, 80, 11, tuck - 5, 27, tuck, 47)
      bezierToXf(ctx, frontXf, scale, tuck + 3, 66, 18, 78, -15, 78)
      ctx.strokeStyle = creaseStroke
      ctx.lineWidth = 1.4 * scale
      ctx.lineCap = "round"
      ctx.stroke()
    }
    return
  }

  // slender
  const seamX = 49.0 - BASE_DEPTH + curl

  ctx.beginPath()
  moveToXf(ctx, backXf, scale, -65, -61)
  bezierToXf(ctx, backXf, scale, -43, -84, 16, -85, 55, -73)
  bezierToXf(ctx, backXf, scale, 89, -62, 96, -29, 80, 8)
  bezierToXf(ctx, backXf, scale, 67, 39, 98 + curl, 49, 73, 72)
  bezierToXf(ctx, backXf, scale, 48, 94, -11, 88, -43, 68)
  bezierToXf(ctx, backXf, scale, -78, 51, -86, 12, -83, -15)
  bezierToXf(ctx, backXf, scale, -85, -37, -77, -51, -65, -61)
  ctx.closePath()
  ctx.fillStyle = backFill
  ctx.fill()

  ctx.beginPath()
  moveToXf(ctx, frontXf, scale, -65, -61)
  bezierToXf(ctx, frontXf, scale, -43, -84, 16, -85, 55, -73)
  bezierToXf(ctx, frontXf, scale, 80, -65, 86, -41, 77, -13)
  bezierToXf(ctx, frontXf, scale, 69, 12, seamX - 6, 18, seamX + 1, 43)
  bezierToXf(ctx, frontXf, scale, seamX + 7, 66, 27, 79, -9, 77)
  bezierToXf(ctx, frontXf, scale, -56, 76, -79, 53, -83, 15)
  bezierToXf(ctx, frontXf, scale, -87, -19, -83, -42, -65, -61)
  ctx.closePath()
  ctx.fillStyle = frontFill
  ctx.fill()

  if (creaseStroke) {
    ctx.beginPath()
    moveToXf(ctx, frontXf, scale, 77, -13)
    bezierToXf(ctx, frontXf, scale, 69, 12, seamX - 6, 18, seamX + 1, 43)
    bezierToXf(ctx, frontXf, scale, seamX + 7, 66, 27, 79, -9, 77)
    ctx.strokeStyle = creaseStroke
    ctx.lineWidth = 1.4 * scale
    ctx.lineCap = "round"
    ctx.stroke()
  }
}

function drawFace(
  ctx: CanvasRenderingContext2D,
  rig: FaceRig,
  lightEyes: boolean,
  cssSize: number,
  eyeSizeBase: number,
  eyeGapBase: number,
  yaw: number,
  pitch: number,
  xf: Mat2,
  scale: number,
  sleeping: boolean,
): void {
  const small = clamp((64.0 - cssSize) / 40.0, 0, 1)
  const eyeSize = Math.min(eyeSizeBase * (1.0 + small * 0.22), 30.0)
  const eyeGap = eyeGapBase * (1.0 + small * 0.1)
  const tilt = rig.headTilt + yaw * pitch * 0.8
  const sinT = Math.sin(tilt)
  const cosT = Math.cos(tilt)
  const sinP = Math.sin(pitch)
  const cosP = Math.cos(pitch)
  const sinY = Math.sin(yaw)
  const cosY = Math.cos(yaw)
  const sphereR = 86.0
  const sphereR2 = sphereR * sphereR
  const perspNum = 360.0 - sphereR

  const project = (x: number, y: number): Pt2 => {
    const rx = x * cosT - y * sinT
    const ry = x * sinT + y * cosT
    const z = Math.sqrt(Math.max(sphereR2 - rx * rx - ry * ry, 1.0))
    const y1 = ry * cosP + z * sinP
    const z1 = z * cosP - ry * sinP
    const x2 = rx * cosY + z1 * sinY
    const z2 = z1 * cosY - rx * sinY
    const p = perspNum / (360.0 - z2)
    const px = x2 * p
    const py = y1 * p
    return [(xf.a * px + xf.c * py + xf.e) * scale, (xf.b * px + xf.d * py + xf.f) * scale]
  }

  const ink = lightEyes ? hslString(40, 30, 98) : hslString(240, 15, 8)
  const minLid = cssSize <= 48.0 ? Math.min(56.0 / Math.max(cssSize, 16.0), 3.5) : 1.2
  const xfScale = Math.max((Math.hypot(xf.a, xf.b) + Math.hypot(xf.c, xf.d)) * 0.5, 0.2)
  const halfTFace = Math.min(Math.max(eyeSize * 0.2, 2.5) * 0.5, 3.2)
  const sides: readonly number[] = [-1.0, 1.0]

  for (const side of sides) {
    const center = side * eyeGap * 0.5
    const open = side < 0 ? rig.leftOpen : rig.rightOpen
    const h = Math.max(eyeSize * 0.96 * open * rig.blink, minLid)
    const w = eyeSize * rig.width
    const angle = side < 0 ? rig.leftAngle : rig.rightAngle
    const sinA = Math.sin(angle)
    const cosA = Math.cos(angle)
    const radius = Math.min(w, h)
    const lidRadius = Math.min(w, Math.max(eyeSize * 0.16, minLid))
    const invW = 1.0 / Math.max(w, 0.01)

    let isFirst = true
    ctx.beginPath()

    const push = (v0: number, v1: number, v2: number, v3: number): void => {
      const ratio = v2 * invW
      const arch = 1.0 - ratio * ratio
      const smileY = v3 - h * 0.6 * arch
      const sleepDroop = sleeping ? eyeSize * 0.18 * arch : 0.0
      const lx = v0 * (1.0 - rig.smile) + v2 * rig.smile
      const ly = v1 * (1.0 - rig.smile) + smileY * rig.smile + sleepDroop
      const [px, py] = project(center + lx * cosA - ly * sinA, lx * sinA + ly * cosA)
      if (isFirst) {
        ctx.moveTo(px, py)
        isFirst = false
      } else {
        ctx.lineTo(px, py)
      }
    }

    for (let corner = 0; corner < 4; corner++) {
      const dir = corner === 0 || corner === 3 ? 1.0 : -1.0
      const sy = corner < 2 ? 1.0 : -1.0
      const cOffX = dir * (w - radius)
      const cOffY = sy * (h - radius)
      const lOffX = dir * (w - lidRadius)

      for (let step = 0; step <= 6; step++) {
        const a = (corner + step / 6.0) * HALF_PI
        const ca = Math.cos(a)
        const sa = Math.sin(a)
        push(cOffX + ca * radius, cOffY + sa * radius, lOffX + ca * lidRadius, sa * lidRadius)
      }

      const endA = (corner + 1) * HALF_PI
      const endCa = Math.cos(endA)
      const endSa = Math.sin(endA)
      const e0 = cOffX + endCa * radius
      const e1 = cOffY + endSa * radius
      const e2 = lOffX + endCa * lidRadius
      const e3 = endSa * lidRadius

      const nextCorner = (corner + 1) % 4
      const nDir = nextCorner === 0 || nextCorner === 3 ? 1.0 : -1.0
      const nSy = nextCorner < 2 ? 1.0 : -1.0
      const n0 = nDir * (w - radius) + endCa * radius
      const n1 = nSy * (h - radius) + endSa * radius
      const n2 = nDir * (w - lidRadius) + endCa * lidRadius
      const n3 = endSa * lidRadius

      for (let step = 1; step <= 4; step++) {
        const f = step / 4.0
        push(e0 + (n0 - e0) * f, e1 + (n1 - e1) * f, e2 + (n2 - e2) * f, e3 + (n3 - e3) * f)
      }
    }

    ctx.closePath()
    ctx.fillStyle = ink
    ctx.fill()

    if (rig.brow > 0.01) {
      const rawAlpha = clamp(rig.brow, 0, 1)
      const browColor = lightEyes
        ? hslString(40, 30, 98, rawAlpha)
        : hslString(240, 15, 8, rawAlpha)
      const y = -eyeSize * 0.95 - 6.0 - rig.browLift + side * rig.browAsymmetry * 0.5
      const browHalfW = Math.min(w + 1.0, Math.max(eyeGap * 0.5 - halfTFace - 1.5, w * 0.5))
      const samples = 12

      ctx.beginPath()
      for (let i = 0; i <= samples; i++) {
        const f = i / samples
        const x = (f * 2.0 - 1.0) * browHalfW
        const [px, py] = project(center + x, y - side * x * rig.browAngle - Math.sin(f * Math.PI) * 1.5)
        if (i === 0) {
          ctx.moveTo(px, py)
        } else {
          ctx.lineTo(px, py)
        }
      }
      ctx.strokeStyle = browColor
      ctx.lineWidth = halfTFace * 2 * xfScale * scale
      ctx.lineCap = "round"
      ctx.lineJoin = "round"
      ctx.stroke()
    }
  }
}

export function drawFoldAvatar(
  ctx: CanvasRenderingContext2D,
  cssSize: number,
  opts: DrawFoldAvatarOptions,
): void {
  if (cssSize <= 0) return

  const shape = parseFoldShape(opts.shape)
  const pose = opts.pose ?? STATIC_AWAKE_POSE
  const scale = cssSize / 200.0
  const [hue, sat, light] = hexToHsl(opts.color)
  const lightEyes = light < 35.0

  const baseRig = opts.rig ?? faceRigFor(parseFoldEyes(opts.eyes))
  const rig: FaceRig =
    pose.animated || pose.sleeping
      ? { ...baseRig, blink: pose.blink }
      : { ...baseRig, blink: 1.0 }

  const motion = pose.animated ? 0.28 : 0.0
  const flutter =
    (Math.sin(pose.phase - 0.5) * 3.0 + rig.bounce * 4.0 + rig.headTilt * 10.0) * motion

  let gazeX: number
  let gazeY: number
  if (pose.animated) {
    const eyeExtent = 23.0 * Math.max(rig.leftOpen, rig.rightOpen) + rig.browLift
    const sizeRoom = Math.max(1.0 - Math.max(eyeExtent - 27.0, 0.0) * 0.018, 0.45)
    const travel = 0.68 * 0.68 * sizeRoom
    gazeX = pose.gazeX * 0.68 * travel + rig.lookX / 180.0
    gazeY = pose.gazeY * 0.62 * travel + rig.lookY / 180.0
  } else {
    gazeX = pose.gazeX + rig.lookX / 180.0
    gazeY = pose.gazeY + rig.lookY / 180.0
  }

  const curl = gazeX * 6.0 + flutter
  const yaw = gazeX * 1.4
  const pitch = gazeY * 1.2
  const cross = Math.sin(yaw) * Math.sin(pitch)
  const faceTurn: Mat2 = {
    a: Math.cos(yaw),
    b: -cross * 0.36,
    c: cross * 0.18,
    d: Math.cos(pitch),
    e: Math.sin(yaw) * 22.0,
    f: Math.sin(pitch) * 17.0,
  }
  const backTurn: Mat2 = {
    a: Math.cos(yaw * 0.7),
    b: -cross * 0.14,
    c: cross * 0.08,
    d: Math.cos(pitch * 0.7),
    e: -Math.sin(yaw) * 15.0,
    f: -Math.sin(pitch) * 10.0,
  }

  const sx = shape === "slender" ? 0.86 : 1.0
  const breath = 1.0 + Math.sin(pose.phase) * motion * 0.025
  const squash = clamp(opts.squash ?? pose.squash, -0.35, 0.35)
  const bounceImpulse = opts.bounceImpulse ?? pose.bounceImpulse
  const squashX = 1.0 + squash
  const squashY = 1.0 - squash * 0.88

  const tx = 100.0 + Math.sin(pose.phase * 23.0) * rig.tremble * motion * 3.5
  const ty =
    100.0 +
    Math.sin(pose.phase) * motion * 3.5 -
    Math.cos(pose.phase * 2.0) * rig.bounce * motion * 8.0 -
    bounceImpulse * 12.0

  const root = mulMat(
    mulMat(
      mulMat(
        mulMat(translateMat(tx, ty), rotateMat(Math.sin(pose.phase) * motion * 0.04)),
        scaleMat(breath * squashX, breath * squashY),
      ),
      scaleMat(sx, 1.0),
    ),
    rotateMat(-0.06 + flutter * 0.002),
  )

  const backXf = mulMat(root, backTurn)
  const frontXf = mulMat(root, faceTurn)
  const frontFill = hslString(hue, sat, light)
  const backFill = hslString(hue + 5.6, sat * 0.85, Math.max(light - 28.0, 0))
  const creaseStroke = cssSize > 48.0 ? hslString(hue, sat * 0.65, 27.0, 0.18) : null

  traceShapePaths(ctx, shape, curl, backXf, frontXf, scale, frontFill, backFill, creaseStroke)

  if (opts.showFace === false) return

  const taper = shape === "petal" ? clamp(-gazeY / 0.3, 0, 1) : 0
  let gxGain: number
  let gyGain: number
  if (shape === "diamond") {
    gxGain = 0.65
    gyGain = 0.65
  } else if (shape === "heart") {
    gxGain = 1.45
    gyGain = 0.95
  } else if (shape === "cloud") {
    gxGain = 1.45
    gyGain = 0.8
  } else if (shape === "escudo") {
    gxGain = 1.45
    gyGain = 1.4
  } else if (shape === "star") {
    gxGain = 1.5
    gyGain = 1.05
  } else {
    gxGain = 1.85 - taper * 0.55
    gyGain = 1.9 - taper * 0.35
  }

  let baseInset: number
  if (shape === "diamond") {
    baseInset = 0.0
  } else if (shape === "petal") {
    baseInset = -4.0
  } else if (shape === "slender" || shape === "pocket") {
    baseInset = -12.0
  } else {
    baseInset = -6.0
  }

  const faceInset = baseInset - Math.max(gazeX - 0.23, 0) * 28.0
  const faceY = shape === "cloud" ? 8.0 : shape === "star" ? 2.0 : -4.0
  const wrap = (angle: number, gain: number): number => 0.62 * Math.tanh((angle * gain) / 0.62)
  const faceXf = mulMat(frontXf, translateMat(faceInset, faceY))

  drawFace(
    ctx,
    rig,
    lightEyes,
    cssSize,
    23.0,
    42.0,
    wrap(gazeX, gxGain),
    wrap(gazeY, gyGain),
    faceXf,
    scale,
    pose.sleeping,
  )
}

export function drawChipFace(
  ctx: CanvasRenderingContext2D,
  cssSize: number,
  eyes: FoldEyesId | (string & {}),
  hexColor: string,
): void {
  if (cssSize <= 0) return
  const [, , light] = hexToHsl(hexColor)
  const rig = faceRigFor(parseFoldEyes(eyes))
  const scale = cssSize / 34.0
  const xf = mulMat(translateMat(17.0, 19.0), scaleMat(0.36, 0.36))
  drawFace(ctx, rig, light < 35.0, 200.0, 24.0, 36.0, 0, 0, xf, scale, false)
}
