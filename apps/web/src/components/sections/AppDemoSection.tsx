import { useCallback, useEffect, useRef, useState } from "react"
import { AnimatePresence, motion } from "motion/react"
import {
  MangoFoldAvatar,
  type FoldEyesId,
  type FoldShapeId,
} from "@/components/avatars"
import { AppleIcon, MoonIcon, SunIcon } from "@/components/icons/brand-icons"
import { LoopsiiButton } from "@/components/ui/LoopsiiButton"
import {
  DESKTOP_SCREENSHOTS,
  IOS_SCREENS,
  RELEASES_URL,
  TESTFLIGHT_URL,
  type ScreenshotAsset,
} from "@/data/links"
import { useLang } from "@/i18n/lang"
import { cn } from "@/lib/cn"
import {
  ensureGsap,
  useInView,
  usePrefersReducedMotion,
} from "@/lib/motion"

type DemoRoomId =
  | "workspace"
  | "bots"
  | "schedules"
  | "journeys"
  | "browser"
  | "providers"
  | "learning"
  | "iphone"

interface DemoRoomSpec {
  readonly id: DemoRoomId
  readonly labelEn: string
  readonly labelEs: string
  readonly desktop?: ScreenshotAsset
  readonly companionIos: ScreenshotAsset
  readonly badgeColor: string
}

const DEFAULT_ROOM: DemoRoomSpec = {
  id: "workspace",
  labelEn: "Chief & Agents",
  labelEs: "Chief y Agentes",
  desktop: DESKTOP_SCREENSHOTS.workspace,
  companionIos: IOS_SCREENS.agents,
  badgeColor: "#f8c48d",
}

const DEMO_ROOMS: readonly DemoRoomSpec[] = [
  DEFAULT_ROOM,
  {
    id: "bots",
    labelEn: "Bots & Groups",
    labelEs: "Bots y Grupos",
    desktop: DESKTOP_SCREENSHOTS.bots,
    companionIos: IOS_SCREENS.groupChat,
    badgeColor: "#b494f0",
  },
  {
    id: "schedules",
    labelEn: "Recurring Tasks",
    labelEs: "Tareas Recurrentes",
    desktop: DESKTOP_SCREENSHOTS.schedules,
    companionIos: IOS_SCREENS.bots,
    badgeColor: "#c4f041",
  },
  {
    id: "journeys",
    labelEn: "UI Journeys",
    labelEs: "Journeys UI",
    desktop: DESKTOP_SCREENSHOTS.journeys,
    companionIos: IOS_SCREENS.bots,
    badgeColor: "#f3bd77",
  },
  {
    id: "browser",
    labelEn: "Live Browser",
    labelEs: "Navegador en Vivo",
    desktop: DESKTOP_SCREENSHOTS.browser,
    companionIos: IOS_SCREENS.agents,
    badgeColor: "#bce6fa",
  },
  {
    id: "providers",
    labelEn: "Providers",
    labelEs: "Proveedores",
    desktop: DESKTOP_SCREENSHOTS.providers,
    companionIos: IOS_SCREENS.providers,
    badgeColor: "#aac2aa",
  },
  {
    id: "learning",
    labelEn: "Memories & Wiki",
    labelEs: "Memorias y Wiki",
    desktop: DESKTOP_SCREENSHOTS.learning,
    companionIos: IOS_SCREENS.bots,
    badgeColor: "#fa8e66",
  },
  {
    id: "iphone",
    labelEn: "iPhone Sync",
    labelEs: "Sync iPhone",
    companionIos: IOS_SCREENS.agents,
    badgeColor: "#91dcf2",
  },
]

interface SpecialistSpec {
  readonly id: string
  readonly name: string
  readonly shape: FoldShapeId
  readonly color: string
  readonly eyes: FoldEyesId
  readonly hoverEyes: FoldEyesId
  readonly statusColor: string
  readonly toastEn: string
  readonly toastEs: string
  readonly roomId: DemoRoomId
}

const DEFAULT_SPECIALIST: SpecialistSpec = {
  id: "nori",
  name: "Nori",
  shape: "escudo",
  color: "#a2e2bc",
  eyes: "focused",
  hoverEyes: "happy",
  statusColor: "#22c55e",
  toastEn: "Nori finished PR checks · 0 errors",
  toastEs: "Nori terminó las pruebas · 0 errores",
  roomId: "journeys",
}

const PRESENCE_SPECIALISTS: readonly SpecialistSpec[] = [
  {
    id: "chief",
    name: "Chief",
    shape: "pocket",
    color: "#f8c48d",
    eyes: "happy",
    hoverEyes: "excited",
    statusColor: "#22c55e",
    toastEn: "Chief routed 3 tasks to isolated worktrees",
    toastEs: "Chief enrutó 3 tareas a worktrees aislados",
    roomId: "workspace",
  },
  DEFAULT_SPECIALIST,
  {
    id: "sol",
    name: "Sol",
    shape: "slender",
    color: "#b494f0",
    eyes: "curious",
    hoverEyes: "focused",
    statusColor: "#f59e0b",
    toastEn: "Sol is coordinating #growth bot group",
    toastEs: "Sol coordina el grupo de bots #growth",
    roomId: "bots",
  },
  {
    id: "vera",
    name: "Vera",
    shape: "cloud",
    color: "#a3e0df",
    eyes: "calm",
    hoverEyes: "curious",
    statusColor: "#f59e0b",
    toastEn: "Vera streamed live browser check · 2.1s",
    toastEs: "Vera transmitió revisión del navegador · 2.1s",
    roomId: "browser",
  },
  {
    id: "mateo",
    name: "Mateo",
    shape: "star",
    color: "#8fb3f5",
    eyes: "wink",
    hoverEyes: "excited",
    statusColor: "#22c55e",
    toastEn: "Mateo queued daily 9:00 AM digest",
    toastEs: "Mateo programó el resumen diario 9:00 AM",
    roomId: "schedules",
  },
]

const IOS_TRIO: readonly ScreenshotAsset[] = [
  IOS_SCREENS.agents,
  IOS_SCREENS.groupChat,
  IOS_SCREENS.providers,
]

const RING_DELAYS = ["0s", "-0.95s", "-1.9s", "-2.85s"] as const

export function AppDemoSection() {
  const { lang, t } = useLang()
  const reducedMotion = usePrefersReducedMotion()

  const sectionRef = useRef<HTMLElement | null>(null)
  const trackRef = useRef<HTMLDivElement | null>(null)
  const headingScaleRef = useRef<HTMLHeadingElement | null>(null)
  const stageRef = useRef<HTMLDivElement | null>(null)
  const tiltRef = useRef<HTMLDivElement | null>(null)
  const platesRef = useRef<(HTMLDivElement | null)[]>([])
  const bezelRef = useRef<HTMLDivElement | null>(null)

  const inView = useInView(stageRef, "120px 0px")
  const [activeRoomId, setActiveRoomId] = useState<DemoRoomId>("workspace")
  const [shotTheme, setShotTheme] = useState<"dark" | "light">("dark")
  const [activeSpecialistId, setActiveSpecialistId] = useState<string>(DEFAULT_SPECIALIST.id)
  const [tourActive, setTourActive] = useState(false)
  const [insideCanvas, setInsideCanvas] = useState(false)

  const activeRoom =
    DEMO_ROOMS.find((room) => room.id === activeRoomId) ?? DEFAULT_ROOM
  const activeSpecialist =
    PRESENCE_SPECIALISTS.find((item) => item.id === activeSpecialistId) ??
    DEFAULT_SPECIALIST

  const rotXToRef = useRef<gsap.QuickToFunc | null>(null)
  const rotYToRef = useRef<gsap.QuickToFunc | null>(null)
  const enteredRef = useRef(false)

  // Sticky 150lvh headline shrink choreography (desktop >= 1024px)
  useEffect(() => {
    const track = trackRef.current
    const heading = headingScaleRef.current
    if (!track || !heading) return

    const gsap = ensureGsap()
    const isDesktop = window.matchMedia("(min-width: 1024px)").matches

    if (!isDesktop || reducedMotion) {
      heading.style.transform = "scale(1) translateZ(0)"
      return
    }

    const measureScale = () => {
      heading.style.transform = "scale(1) translateZ(0)"
      const rect = heading.getBoundingClientRect()
      if (rect.width <= 0) return 1
      const targetW = window.innerWidth * 0.88
      return Math.max(1, Math.min(2.1, targetW / rect.width))
    }

    let maxScale = measureScale()

    const ctx = gsap.context(() => {
      gsap.fromTo(
        heading,
        { scale: () => maxScale },
        {
          scale: 1,
          ease: "none",
          force3D: true,
          scrollTrigger: {
            trigger: track,
            start: "top top-=20%",
            end: "bottom bottom",
            scrub: true,
            invalidateOnRefresh: true,
          },
        },
      )
    }, track)

    const onResize = () => {
      maxScale = measureScale()
    }
    window.addEventListener("resize", onResize, { passive: true })

    return () => {
      window.removeEventListener("resize", onResize)
      ctx.revert()
    }
  }, [lang, reducedMotion])

  // Stage entrance stagger for the 5 pastel plates + frosted glass bezel
  useEffect(() => {
    if (!inView || enteredRef.current) return
    enteredRef.current = true

    const plates = platesRef.current.filter((el): el is HTMLDivElement => el !== null)
    const bezel = bezelRef.current
    if (!bezel) return

    if (reducedMotion) {
      plates.forEach((el) => {
        el.style.opacity = "1"
        el.style.transform = "translate3d(0,0,0) scale(1)"
      })
      bezel.style.opacity = "1"
      bezel.style.transform = "translate3d(0,0,0) scale(1)"
      return
    }

    const gsap = ensureGsap()
    const tl = gsap.timeline()
    tl.fromTo(
      plates,
      { autoAlpha: 0, scale: 0.92, y: 24 },
      {
        autoAlpha: 1,
        scale: 1,
        y: 0,
        duration: 0.85,
        ease: "power3.out",
        stagger: 0.06,
      },
      0,
    ).fromTo(
      bezel,
      { autoAlpha: 0, y: 32, scale: 0.97 },
      { autoAlpha: 1, y: 0, scale: 1, duration: 0.85, ease: "power3.out" },
      0.06,
    )
  }, [inView, reducedMotion])

  // Pointer-driven ±2deg 3D perspective tilt on desktop fine-pointer devices
  useEffect(() => {
    const tilt = tiltRef.current
    if (!tilt) return
    const gsap = ensureGsap()
    rotXToRef.current = gsap.quickTo(tilt, "rotationX", {
      duration: 0.9,
      ease: "power3.out",
    })
    rotYToRef.current = gsap.quickTo(tilt, "rotationY", {
      duration: 0.9,
      ease: "power3.out",
    })
    return () => {
      rotXToRef.current = null
      rotYToRef.current = null
    }
  }, [])

  const resetTilt = useCallback(() => {
    rotXToRef.current?.(0)
    rotYToRef.current?.(0)
  }, [])

  const handleStagePointerMove = useCallback(
    (event: React.PointerEvent<HTMLDivElement>) => {
      if (reducedMotion || insideCanvas || !inView) {
        resetTilt()
        return
      }
      if (event.pointerType !== "mouse" || !stageRef.current) return
      if (window.innerWidth < 1024) return
      const rect = stageRef.current.getBoundingClientRect()
      if (rect.width === 0 || rect.height === 0) return
      const normX = ((event.clientX - rect.left) / rect.width) * 2 - 1
      const normY = ((event.clientY - rect.top) / rect.height) * 2 - 1
      rotXToRef.current?.(normY * -2)
      rotYToRef.current?.(normX * 2)
    },
    [inView, insideCanvas, reducedMotion, resetTilt],
  )

  useEffect(() => {
    if (insideCanvas || reducedMotion || !inView) {
      resetTilt()
    }
  }, [insideCanvas, reducedMotion, inView, resetTilt])

  // Optional auto-guided tour stepping rooms every 3.8s when enabled
  useEffect(() => {
    if (!tourActive || !inView || reducedMotion) return
    const timer = window.setInterval(() => {
      setActiveRoomId((prev) => {
        const idx = DEMO_ROOMS.findIndex((r) => r.id === prev)
        const next = DEMO_ROOMS[(idx + 1) % DEMO_ROOMS.length] ?? DEFAULT_ROOM
        return next.id
      })
    }, 3800)
    return () => {
      window.clearInterval(timer)
    }
  }, [inView, reducedMotion, tourActive])

  const handleSelectRoom = useCallback((id: DemoRoomId) => {
    setTourActive(false)
    setActiveRoomId(id)
  }, [])

  const handleSelectSpecialist = useCallback((spec: SpecialistSpec, jumpRoom: boolean) => {
    setActiveSpecialistId(spec.id)
    if (jumpRoom) {
      setTourActive(false)
      setActiveRoomId(spec.roomId)
    }
  }, [])

  const isDarkFrame = shotTheme === "dark"

  return (
    <section
      ref={sectionRef}
      id="workspace-demo"
      aria-label={t("Interactive Mango Harness showcase", "Demostración interactiva de Mango Harness")}
      className="relative z-[2] -mt-[var(--screen-h)] overflow-x-clip pb-[var(--section)] max-[1023px]:mt-0 max-[1023px]:pt-20"
    >
      {/* Desktop 110lvh sticky heading shrink track */}
      <div
        ref={trackRef}
        className="relative h-[calc(var(--screen-h)*1.1)] max-[1023px]:h-auto max-[1023px]:px-[var(--cont)] max-[1023px]:pb-10"
      >
        <div className="sticky top-0 flex h-[78lvh] items-center justify-center overflow-hidden px-[var(--cont)] max-[1023px]:static max-[1023px]:h-auto max-[1023px]:px-0">
          <h2
            ref={headingScaleRef}
            className="loopsii-h2 origin-center text-center whitespace-nowrap text-black will-change-transform max-[1023px]:whitespace-normal max-[1023px]:text-balance"
          >
            {t("That's why Mango Harness exists", "Por eso existe Mango Harness")}
          </h2>
        </div>
      </div>

      {/* Interactive Showcase Stage */}
      <div
        ref={stageRef}
        onPointerMove={handleStagePointerMove}
        onPointerLeave={resetTilt}
        className="relative mx-auto w-full max-w-[1460px] px-[clamp(24px,4.5vw,68px)] pb-12 pt-8 max-[1023px]:px-[var(--cont)] max-[1023px]:pt-2"
        style={{ perspective: "1400px" }}
      >
        <div
          ref={tiltRef}
          className="relative mx-auto w-full will-change-transform"
          style={{ transformStyle: "preserve-3d" }}
        >
          {/* 5 Pastel Background Plates bleeding behind the frosted bezel */}
          <div
            aria-hidden="true"
            className="pointer-events-none absolute -inset-x-[clamp(14px,3.2vw,44px)] -inset-y-[clamp(14px,2.8vw,38px)] grid grid-cols-6 grid-rows-2 gap-3 max-[639px]:-inset-x-2 max-[639px]:-inset-y-3 max-[639px]:gap-2"
          >
            <div
              ref={(el) => {
                platesRef.current[0] = el
              }}
              className="col-span-2 row-span-1 rounded-[22px] bg-[var(--color-sky)] max-[639px]:rounded-[16px]"
            />
            <div
              ref={(el) => {
                platesRef.current[1] = el
              }}
              className="col-span-2 row-span-1 rounded-[22px] bg-[var(--color-main)] max-[639px]:rounded-[16px]"
            />
            <div
              ref={(el) => {
                platesRef.current[2] = el
              }}
              className="col-span-2 row-span-1 rounded-[22px] bg-[var(--color-coral)] max-[639px]:rounded-[16px]"
            />
            <div
              ref={(el) => {
                platesRef.current[3] = el
              }}
              className="col-span-3 row-span-1 rounded-[22px] bg-[var(--color-sage)] max-[639px]:rounded-[16px]"
            />
            <div
              ref={(el) => {
                platesRef.current[4] = el
              }}
              className="col-span-3 row-span-1 rounded-[22px] bg-[var(--color-apricot)] max-[639px]:rounded-[16px]"
            />
          </div>

          {/* Floating Guided Tour Toggle Pill (top-left above bezel) */}
          <button
            type="button"
            onClick={() => {
              setTourActive((prev) => !prev)
            }}
            className="absolute -top-12 left-4 z-30 inline-flex cursor-pointer items-center gap-2 rounded-full border border-white/15 bg-[#1b1b1e] px-3.5 py-1.5 text-[12px] font-medium text-[#fcfcfc] shadow-[0_12px_28px_rgba(0,0,0,0.22)] transition-transform hover:scale-[1.03] focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-[var(--color-main)] max-[639px]:hidden"
          >
            <span
              className={cn(
                "size-1.5 rounded-full transition-colors",
                tourActive ? "bg-[var(--color-main)] animate-pulse" : "bg-white/50",
              )}
            />
            {tourActive
              ? t("Pause tour", "Pausar tour")
              : t("Show tour", "Ver tour")}
          </button>

          {/* Floating macOS-style Completion Toast Pill (top-right) */}
          <AnimatePresence mode="wait">
            <motion.button
              key={activeSpecialist.id + shotTheme}
              type="button"
              onClick={() => {
                handleSelectRoom(activeSpecialist.roomId)
              }}
              initial={reducedMotion ? undefined : { opacity: 0, y: -8, scale: 0.96 }}
              animate={{ opacity: 1, y: 0, scale: 1 }}
              exit={reducedMotion ? undefined : { opacity: 0, y: -6, scale: 0.97 }}
              transition={{ duration: 0.28, ease: [0.22, 1, 0.36, 1] }}
              className="absolute -top-12 right-4 z-30 inline-flex max-w-[340px] cursor-pointer items-center gap-2.5 rounded-full border border-black/10 bg-white/95 py-1.5 pl-1.5 pr-4 text-left text-[12.5px] font-medium text-black shadow-[0_16px_38px_-12px_rgba(0,0,0,0.25)] backdrop-blur-md transition-transform hover:scale-[1.02] max-[639px]:hidden"
            >
              <span className="relative inline-flex size-7 shrink-0 items-center justify-center rounded-full bg-black/5">
                <MangoFoldAvatar
                  shape={activeSpecialist.shape}
                  color={activeSpecialist.color}
                  eyes={activeSpecialist.eyes}
                  hoverEyes={activeSpecialist.hoverEyes}
                  size={24}
                  seed={`toast-${activeSpecialist.id}`}
                  animated={inView && !reducedMotion}
                  interactive={false}
                  trackPointer={false}
                />
                <span
                  className="absolute -bottom-0.5 -right-0.5 size-2.5 rounded-full border-2 border-white"
                  style={{ backgroundColor: activeSpecialist.statusColor }}
                />
              </span>
              <span className="truncate">
                {lang === "es"
                  ? activeSpecialist.toastEs
                  : activeSpecialist.toastEn}
              </span>
            </motion.button>
          </AnimatePresence>

          {/* Frosted Glass Bezel (12px padding, rounded-[30px]) */}
          <div
            ref={bezelRef}
            className="relative z-10 rounded-[30px] border border-white/75 bg-white/55 p-3 shadow-[0_40px_90px_-40px_rgba(0,0,0,0.35),inset_0_1px_0_rgba(255,255,255,0.85)] backdrop-blur-xl max-[639px]:rounded-[22px] max-[639px]:p-2"
          >
            {/* Interactive Canvas Viewport */}
            <div
              onPointerEnter={() => {
                setInsideCanvas(true)
              }}
              onPointerLeave={() => {
                setInsideCanvas(false)
              }}
              onPointerDown={() => {
                resetTilt()
              }}
              className={cn(
                "relative overflow-hidden rounded-[18px] border transition-colors duration-300 max-[639px]:rounded-[14px]",
                isDarkFrame
                  ? "border-white/10 bg-[#0d0d0f] text-[#f4f4f5]"
                  : "border-black/10 bg-[#f6f6f4] text-[#111113]",
              )}
            >
              {/* Top Showcase Toolbar: Window Dots + Room Switcher + Theme Toggle */}
              <div
                className={cn(
                  "flex flex-wrap items-center justify-between gap-2 border-b px-3.5 py-2.5",
                  isDarkFrame
                    ? "border-white/10 bg-[#141417]"
                    : "border-black/8 bg-white/90",
                )}
              >
                <div className="flex items-center gap-3 min-w-0 flex-1">
                  {/* Minimal traffic lights */}
                  <div aria-hidden="true" className="hidden items-center gap-1.5 sm:flex">
                    <span className="size-2.5 rounded-full bg-[#ff5f57]/90" />
                    <span className="size-2.5 rounded-full bg-[#febc2e]/90" />
                    <span className="size-2.5 rounded-full bg-[#28c840]/90" />
                  </div>

                  {/* Room Switcher Tabs */}
                  <div
                    role="tablist"
                    aria-label={t("Workspace views", "Vistas del espacio")}
                    className="flex min-w-0 flex-1 items-center gap-1 overflow-x-auto pb-0.5 [scrollbar-width:none] [&::-webkit-scrollbar]:hidden"
                  >
                    {DEMO_ROOMS.map((room) => {
                      const selected = room.id === activeRoom.id
                      return (
                        <button
                          key={room.id}
                          type="button"
                          role="tab"
                          aria-selected={selected}
                          onClick={() => {
                            handleSelectRoom(room.id)
                          }}
                          className={cn(
                            "inline-flex shrink-0 cursor-pointer items-center gap-1.5 whitespace-nowrap rounded-full px-3 py-1.5 text-[12px] font-medium transition-colors",
                            selected
                              ? isDarkFrame
                                ? "bg-white text-black"
                                : "bg-black text-white"
                              : isDarkFrame
                                ? "text-white/70 hover:bg-white/10 hover:text-white"
                                : "text-black/65 hover:bg-black/6 hover:text-black",
                          )}
                        >
                          <span
                            className="size-1.5 rounded-full"
                            style={{ backgroundColor: room.badgeColor }}
                          />
                          {lang === "es" ? room.labelEs : room.labelEn}
                        </button>
                      )
                    })}
                  </div>
                </div>

                {/* Light / Dark Screenshot Theme Toggle */}
                <div
                  role="group"
                  aria-label={t("Screenshot theme", "Tema de la captura")}
                  className={cn(
                    "inline-flex shrink-0 items-center rounded-full border p-0.5",
                    isDarkFrame
                      ? "border-white/15 bg-black/40"
                      : "border-black/10 bg-black/5",
                  )}
                >
                  <button
                    type="button"
                    aria-label={t("Light preview", "Vista clara")}
                    aria-pressed={!isDarkFrame}
                    onClick={() => {
                      setShotTheme("light")
                    }}
                    className={cn(
                      "inline-flex size-6.5 cursor-pointer items-center justify-center rounded-full transition-colors",
                      !isDarkFrame
                        ? "bg-white text-black shadow-sm"
                        : "text-white/60 hover:text-white",
                    )}
                  >
                    <SunIcon className="size-3.5" />
                  </button>
                  <button
                    type="button"
                    aria-label={t("Dark preview", "Vista oscura")}
                    aria-pressed={isDarkFrame}
                    onClick={() => {
                      setShotTheme("dark")
                    }}
                    className={cn(
                      "inline-flex size-6.5 cursor-pointer items-center justify-center rounded-full transition-colors",
                      isDarkFrame
                        ? "bg-white/15 text-white shadow-sm"
                        : "text-black/55 hover:text-black",
                    )}
                  >
                    <MoonIcon className="size-3.5" />
                  </button>
                </div>
              </div>

              {/* Main Stage Screenshot Area */}
              <div className="relative aspect-[16/10.4] w-full overflow-hidden max-[639px]:aspect-[4/3.6]">
                <AnimatePresence mode="wait">
                  {activeRoom.desktop ? (
                    <motion.div
                      key={`${activeRoom.id}-${shotTheme}`}
                      initial={reducedMotion ? undefined : { opacity: 0, y: 8 }}
                      animate={{ opacity: 1, y: 0 }}
                      exit={reducedMotion ? undefined : { opacity: 0, y: -4 }}
                      transition={{ duration: 0.32, ease: [0.22, 1, 0.36, 1] }}
                      className="relative size-full"
                    >
                      <img
                        src={
                          isDarkFrame
                            ? activeRoom.desktop.srcDark
                            : activeRoom.desktop.srcLight
                        }
                        alt={
                          lang === "es"
                            ? activeRoom.desktop.altEs
                            : activeRoom.desktop.altEn
                        }
                        width={activeRoom.desktop.width}
                        height={activeRoom.desktop.height}
                        loading="lazy"
                        decoding="async"
                        className="size-full object-cover object-top"
                      />

                      {/* Subtle bottom gradient so presence dock stays effortlessly readable */}
                      <div
                        aria-hidden="true"
                        className={cn(
                          "pointer-events-none absolute inset-x-0 bottom-0 h-32",
                          isDarkFrame
                            ? "bg-gradient-to-t from-black/70 via-black/25 to-transparent"
                            : "bg-gradient-to-t from-white/80 via-white/30 to-transparent",
                        )}
                      />

                      {/* Floating iPhone Companion Preview (bottom-right, desktop/tablet) */}
                      <button
                        type="button"
                        onClick={() => {
                          handleSelectRoom("iphone")
                        }}
                        aria-label={t("Open iPhone sync view", "Abrir vista de sync en iPhone")}
                        className={cn(
                          "group absolute bottom-4 right-4 z-20 hidden w-[clamp(112px,13.5%,168px)] cursor-pointer overflow-hidden rounded-[26px] border-2 p-1 shadow-[0_24px_48px_-14px_rgba(0,0,0,0.45)] transition-transform duration-300 hover:-translate-y-1.5 hover:scale-[1.03] sm:block",
                          isDarkFrame
                            ? "border-white/25 bg-[#121215]"
                            : "border-black/20 bg-white",
                        )}
                      >
                        <img
                          src={
                            isDarkFrame
                              ? activeRoom.companionIos.srcDark
                              : activeRoom.companionIos.srcLight
                          }
                          alt={
                            lang === "es"
                              ? activeRoom.companionIos.altEs
                              : activeRoom.companionIos.altEn
                          }
                          width={activeRoom.companionIos.width}
                          height={activeRoom.companionIos.height}
                          loading="lazy"
                          decoding="async"
                          className="aspect-[1206/2622] w-full rounded-[20px] object-cover"
                        />
                        <span className="pointer-events-none absolute inset-x-2 bottom-2.5 rounded-full bg-black/75 px-2 py-0.5 text-center font-mono text-[9.5px] font-medium text-white opacity-0 backdrop-blur-sm transition-opacity group-hover:opacity-100">
                          {t("iPhone sync", "Sync iPhone")}
                        </span>
                      </button>
                    </motion.div>
                  ) : (
                    <motion.div
                      key={`iphone-trio-${shotTheme}`}
                      initial={reducedMotion ? undefined : { opacity: 0, y: 10 }}
                      animate={{ opacity: 1, y: 0 }}
                      exit={reducedMotion ? undefined : { opacity: 0, y: -6 }}
                      transition={{ duration: 0.35, ease: [0.22, 1, 0.36, 1] }}
                      className={cn(
                        "flex size-full flex-col items-center justify-center gap-5 px-6 py-8",
                        isDarkFrame
                          ? "bg-[radial-gradient(ellipse_at_top,rgba(145,220,242,0.16),transparent_60%),#0e0e11]"
                          : "bg-[radial-gradient(ellipse_at_top,rgba(145,220,242,0.28),transparent_60%),#f4f4f1]",
                      )}
                    >
                      <div className="text-center">
                        <p className="loopsii-label opacity-65">
                          {t("Real-time Tailscale sync", "Sincronización Tailscale en vivo")}
                        </p>
                        <p className="mt-1.5 text-[clamp(16px,1.8vw,24px)] font-semibold tracking-[-0.02em]">
                          {t(
                            "Every bot, agent & provider on iPhone",
                            "Cada bot, agente y proveedor en iPhone",
                          )}
                        </p>
                      </div>
                      <div className="flex w-full max-w-[780px] items-center justify-center gap-3 sm:gap-6">
                        {IOS_TRIO.map((screen, idx) => (
                          <div
                            key={screen.id}
                            className={cn(
                              "w-[30%] max-w-[215px] overflow-hidden rounded-[22px] border-2 p-1 shadow-[0_26px_54px_-18px_rgba(0,0,0,0.42)] transition-transform sm:rounded-[30px] sm:p-1.5",
                              idx === 1 ? "scale-[1.06] z-10" : "opacity-92",
                              isDarkFrame
                                ? "border-white/20 bg-[#121215]"
                                : "border-black/15 bg-white",
                            )}
                          >
                            <img
                              src={isDarkFrame ? screen.srcDark : screen.srcLight}
                              alt={lang === "es" ? screen.altEs : screen.altEn}
                              width={screen.width}
                              height={screen.height}
                              loading="lazy"
                              decoding="async"
                              className="aspect-[1206/2622] w-full rounded-[16px] object-cover sm:rounded-[22px]"
                            />
                          </div>
                        ))}
                      </div>
                    </motion.div>
                  )}
                </AnimatePresence>

                {/* Live Animated Mango Fold Avatar Presence Dock (bottom-left) */}
                <div
                  className={cn(
                    "absolute bottom-3.5 left-3.5 z-20 flex items-center gap-1 rounded-full border px-2 py-1.5 shadow-[0_14px_34px_-12px_rgba(0,0,0,0.38)] backdrop-blur-md max-[639px]:hidden",
                    isDarkFrame
                      ? "border-white/15 bg-[#151518]/88"
                      : "border-black/10 bg-white/90",
                  )}
                >
                  {PRESENCE_SPECIALISTS.map((spec) => {
                    const selected = spec.id === activeSpecialist.id
                    return (
                      <button
                        key={spec.id}
                        type="button"
                        onMouseEnter={() => {
                          handleSelectSpecialist(spec, false)
                        }}
                        onFocus={() => {
                          handleSelectSpecialist(spec, false)
                        }}
                        onClick={() => {
                          handleSelectSpecialist(spec, true)
                        }}
                        aria-label={`${spec.name}: ${lang === "es" ? spec.toastEs : spec.toastEn}`}
                        className={cn(
                          "group relative inline-flex cursor-pointer items-center gap-1.5 rounded-full p-1 transition-all",
                          selected
                            ? isDarkFrame
                              ? "bg-white/15 pr-2.5"
                              : "bg-black/8 pr-2.5"
                            : "hover:bg-black/5",
                        )}
                      >
                        <span className="relative inline-flex size-8 items-center justify-center rounded-full">
                          <MangoFoldAvatar
                            shape={spec.shape}
                            color={spec.color}
                            eyes={spec.eyes}
                            hoverEyes={spec.hoverEyes}
                            size={30}
                            seed={`dock-${spec.id}`}
                            animated={inView && !reducedMotion}
                            interactive
                            trackPointer
                          />
                          <span
                            className="absolute bottom-0 right-0 size-2.5 rounded-full border-[1.5px] border-[#151518]"
                            style={{ backgroundColor: spec.statusColor }}
                          />
                        </span>
                        {selected ? (
                          <span className="whitespace-nowrap text-[11.5px] font-semibold">
                            {spec.name}
                          </span>
                        ) : null}
                      </button>
                    )
                  })}
                </div>

                {/* Active Room Caption Pill (top-left inside canvas on mobile / compact) */}
                <div
                  className={cn(
                    "pointer-events-none absolute left-3 top-3 z-20 hidden rounded-full border px-2.5 py-1 text-[11px] font-medium backdrop-blur-md max-[639px]:inline-flex",
                    isDarkFrame
                      ? "border-white/15 bg-black/65 text-white"
                      : "border-black/10 bg-white/85 text-black",
                  )}
                >
                  {lang === "es" ? activeRoom.labelEs : activeRoom.labelEn}
                </div>
              </div>

              {/* Mobile Presence Dock + Status Readout */}
              <div
                className={cn(
                  "flex flex-col gap-2 border-t px-3 py-2.5 sm:hidden",
                  isDarkFrame
                    ? "border-white/10 bg-[#141417]"
                    : "border-black/10 bg-white",
                )}
              >
                <div className="flex items-center justify-between gap-2">
                  <div className="flex items-center gap-1.5">
                    {PRESENCE_SPECIALISTS.map((spec) => {
                      const selected = spec.id === activeSpecialist.id
                      return (
                        <button
                          key={spec.id}
                          type="button"
                          onClick={() => {
                            handleSelectSpecialist(spec, true)
                          }}
                          className={cn(
                            "relative rounded-full p-0.5 transition-transform",
                            selected && "scale-110 ring-2 ring-[var(--color-main)]",
                          )}
                        >
                          <MangoFoldAvatar
                            shape={spec.shape}
                            color={spec.color}
                            eyes={spec.eyes}
                            hoverEyes={spec.hoverEyes}
                            size={28}
                            seed={`mobile-dock-${spec.id}`}
                            animated={inView && !reducedMotion}
                            interactive
                            trackPointer={false}
                          />
                        </button>
                      )
                    })}
                  </div>
                  <span className="font-mono text-[10px] uppercase tracking-wider opacity-60">
                    {activeSpecialist.name}
                  </span>
                </div>
                <p className="truncate text-[12px] font-medium opacity-85">
                  {lang === "es"
                    ? activeSpecialist.toastEs
                    : activeSpecialist.toastEn}
                </p>
              </div>
            </div>
          </div>
        </div>

        {/* Overlapping Bottom Pulsing CTA with 4 Staggered 3.8s Rings */}
        <div className="relative z-30 mx-auto -mt-8 flex w-fit max-w-full flex-col items-center justify-center sm:-mt-10">
          <div className="relative rounded-[26px] border border-black/8 bg-white/75 p-3 shadow-[0_24px_60px_-20px_rgba(0,0,0,0.2)] backdrop-blur-xl sm:rounded-full sm:p-3.5">
            {/* 4 concentric pulsing rings */}
            <div aria-hidden="true" className="pointer-events-none absolute inset-0">
              {RING_DELAYS.map((delay) => (
                <span
                  key={delay}
                  className="mh-cta-ring absolute inset-0 rounded-[26px] border border-black/22 sm:rounded-full"
                  style={{
                    animationDelay: delay,
                    animationPlayState:
                      inView && !reducedMotion ? "running" : "paused",
                  }}
                />
              ))}
            </div>

            <div className="relative z-10 flex flex-wrap items-center justify-center gap-2.5">
              <LoopsiiButton
                href={RELEASES_URL}
                external
                size="md"
              >
                {t("Download Latest Release", "Descargar última versión")}
              </LoopsiiButton>

              <a
                href={TESTFLIGHT_URL}
                target="_blank"
                rel="noreferrer noopener"
                className="inline-flex min-h-[46px] items-center justify-center gap-2 whitespace-nowrap rounded-full border border-black/15 bg-white px-5 py-2.5 text-[14.5px] font-medium text-black transition-all hover:border-black/35 hover:bg-[#f7f7f5]"
              >
                <AppleIcon className="size-4 shrink-0" />
                <span>{t("iPhone TestFlight", "TestFlight iPhone")}</span>
              </a>
            </div>
          </div>
        </div>
      </div>
    </section>
  )
}
