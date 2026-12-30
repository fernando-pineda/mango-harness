import { useCallback, useEffect, useRef, useState } from "react"
import { AnimatePresence, motion } from "motion/react"
import {
  MangoFoldAvatar,
  type FoldEyesId,
  type FoldShapeId,
} from "@/components/avatars"
import {
  AppleIcon,
  MoonIcon,
  SmartphoneIcon,
  SunIcon,
} from "@/components/icons/brand-icons"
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
  | "home"
  | "group"
  | "drawer"
  | "schedules"
  | "journeys"
  | "ios"

interface DemoRoomSpec {
  readonly id: DemoRoomId
  readonly labelEn: string
  readonly labelEs: string
  readonly titleEn: string
  readonly titleEs: string
  readonly subtitleEn: string
  readonly subtitleEs: string
  readonly desktop?: ScreenshotAsset
}

const DEFAULT_ROOM: DemoRoomSpec = {
  id: "home",
  labelEn: "Bots",
  labelEs: "Bots",
  titleEn: DESKTOP_SCREENSHOTS.home.titleEn,
  titleEs: DESKTOP_SCREENSHOTS.home.titleEs,
  subtitleEn: DESKTOP_SCREENSHOTS.home.subtitleEn,
  subtitleEs: DESKTOP_SCREENSHOTS.home.subtitleEs,
  desktop: DESKTOP_SCREENSHOTS.home,
}

const DEMO_ROOMS: readonly DemoRoomSpec[] = [
  DEFAULT_ROOM,
  {
    id: "group",
    labelEn: "Group Chat",
    labelEs: "Chat grupal",
    titleEn: DESKTOP_SCREENSHOTS.group.titleEn,
    titleEs: DESKTOP_SCREENSHOTS.group.titleEs,
    subtitleEn: DESKTOP_SCREENSHOTS.group.subtitleEn,
    subtitleEs: DESKTOP_SCREENSHOTS.group.subtitleEs,
    desktop: DESKTOP_SCREENSHOTS.group,
  },
  {
    id: "drawer",
    labelEn: "Agent Drawer",
    labelEs: "Cajón de agente",
    titleEn: DESKTOP_SCREENSHOTS.drawer.titleEn,
    titleEs: DESKTOP_SCREENSHOTS.drawer.titleEs,
    subtitleEn: DESKTOP_SCREENSHOTS.drawer.subtitleEn,
    subtitleEs: DESKTOP_SCREENSHOTS.drawer.subtitleEs,
    desktop: DESKTOP_SCREENSHOTS.drawer,
  },
  {
    id: "schedules",
    labelEn: "Schedules",
    labelEs: "Horarios",
    titleEn: DESKTOP_SCREENSHOTS.schedules.titleEn,
    titleEs: DESKTOP_SCREENSHOTS.schedules.titleEs,
    subtitleEn: DESKTOP_SCREENSHOTS.schedules.subtitleEn,
    subtitleEs: DESKTOP_SCREENSHOTS.schedules.subtitleEs,
    desktop: DESKTOP_SCREENSHOTS.schedules,
  },
  {
    id: "journeys",
    labelEn: "Journeys",
    labelEs: "Journeys",
    titleEn: DESKTOP_SCREENSHOTS.journeys.titleEn,
    titleEs: DESKTOP_SCREENSHOTS.journeys.titleEs,
    subtitleEn: DESKTOP_SCREENSHOTS.journeys.subtitleEn,
    subtitleEs: DESKTOP_SCREENSHOTS.journeys.subtitleEs,
    desktop: DESKTOP_SCREENSHOTS.journeys,
  },
  {
    id: "ios",
    labelEn: "iPhone",
    labelEs: "iPhone",
    titleEn: "Native SwiftUI companion over Tailscale",
    titleEs: "App nativa SwiftUI por Tailscale",
    subtitleEn: "BotsHomeView · Bot DM · Create Bot Fold avatar picker",
    subtitleEs: "BotsHomeView · Chat con bot · Selector de avatar Fold",
  },
]

interface BotPresenceSpec {
  readonly id: string
  readonly name: string
  readonly shape: FoldShapeId
  readonly color: string
  readonly eyes: FoldEyesId
  readonly hoverEyes: FoldEyesId
  readonly sleeping: boolean
  readonly roleEn: string
  readonly roleEs: string
  readonly statusEn: string
  readonly statusEs: string
  readonly roomId: DemoRoomId
}

const DEFAULT_BOT: BotPresenceSpec = {
  id: "sol",
  name: "Sol",
  shape: "flower",
  color: "#b494f0",
  eyes: "happy",
  hoverEyes: "excited",
  sleeping: false,
  roleEn: "Growth Supervisor",
  roleEs: "Supervisora de Growth",
  statusEn: "Sol delivered the 9:16 morning recap",
  statusEs: "Sol envió el resumen matutino de las 9:16",
  roomId: "home",
}

const BOT_PRESENCE: readonly BotPresenceSpec[] = [
  DEFAULT_BOT,
  {
    id: "vera",
    name: "Vera",
    shape: "petal",
    color: "#b6e37a",
    eyes: "calm",
    hoverEyes: "happy",
    sleeping: false,
    roleEn: "Media buyer",
    roleEs: "Compra de medios",
    statusEn: "Vera answered @Vera in Growth · CPA 13% below avg",
    statusEs: "Vera respondió a @Vera en Growth · CPA 13% bajo el promedio",
    roomId: "group",
  },
  {
    id: "mateo",
    name: "Mateo",
    shape: "cloud",
    color: "#f8c48d",
    eyes: "focused",
    hoverEyes: "excited",
    sleeping: false,
    roleEn: "Copy & creatives",
    roleEs: "Copy y creatividades",
    statusEn: "Mateo scheduled Daily pulse · Mon–Fri 9:00",
    statusEs: "Mateo programó Daily pulse · Lun–Vie 9:00",
    roomId: "schedules",
  },
  {
    id: "luma",
    name: "Luma",
    shape: "star",
    color: "#a3e0df",
    eyes: "curious",
    hoverEyes: "focused",
    sleeping: false,
    roleEn: "Product Supervisor",
    roleEs: "Supervisora de Producto",
    statusEn: "Luma published 4 visual UI journeys for review",
    statusEs: "Luma publicó 4 journeys UI para revisión",
    roomId: "journeys",
  },
  {
    id: "kira",
    name: "Kira",
    shape: "heart",
    color: "#f094d0",
    eyes: "sleepy",
    hoverEyes: "shy",
    sleeping: true,
    roleEn: "Organic content",
    roleEs: "Contenido orgánico",
    statusEn: "Kira is paused · Milo runs inside an on-demand drawer",
    statusEs: "Kira está en pausa · Milo corre en un cajón bajo demanda",
    roomId: "drawer",
  },
]

const IOS_TRIO: readonly ScreenshotAsset[] = [
  IOS_SCREENS.home,
  IOS_SCREENS.dm,
  IOS_SCREENS.create,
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
  const bezelRef = useRef<HTMLDivElement | null>(null)

  const inView = useInView(stageRef, "120px 0px")
  const [activeRoomId, setActiveRoomId] = useState<DemoRoomId>("home")
  const [shotTheme, setShotTheme] = useState<"dark" | "light">("dark")
  const [activeBotId, setActiveBotId] = useState<string>(DEFAULT_BOT.id)
  const [tourActive, setTourActive] = useState(false)
  const [insideCanvas, setInsideCanvas] = useState(false)

  const activeRoom =
    DEMO_ROOMS.find((room) => room.id === activeRoomId) ?? DEFAULT_ROOM
  const activeBot =
    BOT_PRESENCE.find((bot) => bot.id === activeBotId) ?? DEFAULT_BOT

  const rotXToRef = useRef<gsap.QuickToFunc | null>(null)
  const rotYToRef = useRef<gsap.QuickToFunc | null>(null)
  const enteredRef = useRef(false)

  // Compact desktop lg:h-[85lvh] sticky heading shrink choreography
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
      const targetW = window.innerWidth * 0.84
      return Math.max(1, Math.min(1.65, targetW / rect.width))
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
            start: "top bottom-=10%",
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

  // Entrance transition for the monochrome bezel
  useEffect(() => {
    if (!inView || enteredRef.current) return
    enteredRef.current = true

    const bezel = bezelRef.current
    if (!bezel) return

    if (reducedMotion) {
      bezel.style.opacity = "1"
      bezel.style.transform = "translate3d(0,0,0) scale(1)"
      return
    }

    const gsap = ensureGsap()
    gsap.fromTo(
      bezel,
      { autoAlpha: 0, y: 24, scale: 0.985 },
      { autoAlpha: 1, y: 0, scale: 1, duration: 0.72, ease: "power3.out" },
    )
  }, [inView, reducedMotion])

  // Subtle fine-pointer ±2° 3D perspective tilt on the monochrome bezel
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

  // Optional guided tour cycling through all v0.1.3 rooms every 4s
  useEffect(() => {
    if (!tourActive || !inView || reducedMotion) return
    const timer = window.setInterval(() => {
      setActiveRoomId((prev) => {
        const idx = DEMO_ROOMS.findIndex((room) => room.id === prev)
        const next = DEMO_ROOMS[(idx + 1) % DEMO_ROOMS.length] ?? DEFAULT_ROOM
        return next.id
      })
    }, 4000)
    return () => {
      window.clearInterval(timer)
    }
  }, [inView, reducedMotion, tourActive])

  const handleSelectRoom = useCallback((id: DemoRoomId) => {
    setTourActive(false)
    setActiveRoomId(id)
  }, [])

  const handleSelectBot = useCallback((bot: BotPresenceSpec, jumpRoom: boolean) => {
    setActiveBotId(bot.id)
    if (jumpRoom) {
      setTourActive(false)
      setActiveRoomId(bot.roomId)
    }
  }, [])

  const isDarkFrame = shotTheme === "dark"

  return (
    <section
      ref={sectionRef}
      id="workspace-demo"
      aria-label={t(
        "Interactive Bots-only v0.1.3 showcase",
        "Demostración interactiva solo de Bots v0.1.3",
      )}
      className="relative z-[2] overflow-x-clip bg-[#ffffff] pb-[var(--section)] text-[#1c1c1e]"
    >
      {/* Compact desktop lg:h-[85lvh] sticky heading shrink track */}
      <div
        ref={trackRef}
        className="relative lg:h-[85lvh] max-[1023px]:h-auto max-[1023px]:px-[var(--cont)] max-[1023px]:pb-8 max-[1023px]:pt-16"
      >
        <div className="sticky top-0 flex h-[60lvh] flex-col items-center justify-center overflow-hidden px-[var(--cont)] max-[1023px]:static max-[1023px]:h-auto max-[1023px]:px-0">
          <h2
            ref={headingScaleRef}
            className="origin-center text-center font-sans text-[clamp(30px,calc(64*var(--u-head)),68px)] font-medium leading-[1.04] tracking-[-0.032em] whitespace-nowrap text-[#1c1c1e] will-change-transform max-[1023px]:whitespace-normal max-[1023px]:text-balance"
          >
            {t("Meet the Bots-only workspace", "Conoce el espacio solo de Bots")}
          </h2>
          <p className="mt-3 hidden max-w-[38ch] text-center text-[14.5px] leading-snug text-[#6e6e73] max-[1023px]:block">
            {t(
              "Native desktop and iPhone captures from v0.1.3, synced over Tailscale.",
              "Capturas nativas de escritorio e iPhone v0.1.3, sincronizadas por Tailscale.",
            )}
          </p>
        </div>
      </div>

      {/* Interactive Showcase Stage */}
      <div
        ref={stageRef}
        onPointerMove={handleStagePointerMove}
        onPointerLeave={resetTilt}
        className="relative mx-auto w-full max-w-[1400px] px-[clamp(20px,4vw,56px)] pb-6 pt-2 max-[1023px]:px-[var(--cont)]"
        style={{ perspective: "1400px" }}
      >
        {/* Top Header Bar ABOVE the bezel — Show tour toggle + live status line */}
        <div className="mb-6 flex flex-wrap items-center justify-between gap-x-6 gap-y-3 px-1">
          <div className="flex flex-wrap items-center gap-3">
            <button
              type="button"
              onClick={() => {
                setTourActive((prev) => !prev)
              }}
              className={cn(
                "inline-flex cursor-pointer items-center gap-2 rounded-full border px-3.5 py-1.5 text-[12px] font-medium transition-colors focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-[#1c1c1e]",
                tourActive
                  ? "border-[#1c1c1e] bg-[#1c1c1e] text-[#ffffff]"
                  : "border-[#e5e5e5] bg-[#f5f5f3] text-[#1c1c1e] hover:border-[#1c1c1e]/35",
              )}
            >
              <span
                aria-hidden="true"
                className={cn(
                  "size-1.5 rounded-full transition-colors",
                  tourActive
                    ? "animate-pulse bg-[#ffffff]"
                    : "bg-[#6e6e73]",
                )}
              />
              {tourActive
                ? t("Pause tour", "Pausar tour")
                : t("Show tour", "Ver tour")}
            </button>

            <span className="font-mono text-[11px] font-medium uppercase tracking-[0.08em] text-[#6e6e73]">
              {t("v0.1.3 · Real captures", "v0.1.3 · Capturas reales")}
            </span>
          </div>

          <AnimatePresence mode="wait">
            <motion.button
              key={activeBot.id}
              type="button"
              onClick={() => {
                handleSelectRoom(activeBot.roomId)
              }}
              initial={reducedMotion ? undefined : { opacity: 0, y: -4 }}
              animate={{ opacity: 1, y: 0 }}
              exit={reducedMotion ? undefined : { opacity: 0, y: 4 }}
              transition={{ duration: 0.22, ease: [0.22, 1, 0.36, 1] }}
              className="inline-flex max-w-full cursor-pointer items-center gap-2 text-left text-[13px] font-medium text-[#1c1c1e] transition-opacity hover:opacity-75 focus-visible:outline-2 focus-visible:outline-offset-4 focus-visible:outline-[#1c1c1e]"
            >
              <span
                aria-hidden="true"
                className={cn(
                  "size-1.5 shrink-0 rounded-full",
                  activeBot.sleeping ? "bg-[#a1a1a6]" : "bg-[#1c1c1e]",
                )}
              />
              <span className="truncate">
                {lang === "es" ? activeBot.statusEs : activeBot.statusEn}
              </span>
            </motion.button>
          </AnimatePresence>
        </div>

        {/* Interactive Fold Avatar Presence Row — ZERO circle/tile/box cards behind avatars */}
        <div
          role="group"
          aria-label={t(
            "Select a bot to inspect its workspace view",
            "Selecciona un bot para ver su espacio",
          )}
          className="mb-7 flex flex-wrap items-end justify-center gap-x-8 gap-y-4 px-1 max-[639px]:justify-start max-[639px]:gap-x-5"
        >
          {BOT_PRESENCE.map((bot) => {
            const selected = bot.id === activeBot.id
            return (
              <button
                key={bot.id}
                type="button"
                aria-pressed={selected}
                aria-label={`${bot.name} — ${lang === "es" ? bot.roleEs : bot.roleEn}`}
                onMouseEnter={() => {
                  handleSelectBot(bot, false)
                }}
                onFocus={() => {
                  handleSelectBot(bot, false)
                }}
                onClick={() => {
                  handleSelectBot(bot, true)
                }}
                className="group flex cursor-pointer flex-col items-center gap-1.5 bg-transparent p-0 focus-visible:outline-2 focus-visible:outline-offset-4 focus-visible:outline-[#1c1c1e]"
              >
                <span
                  className={cn(
                    "block transition-transform duration-200",
                    selected
                      ? "-translate-y-0.5 scale-[1.06]"
                      : "opacity-85 group-hover:-translate-y-0.5 group-hover:opacity-100",
                  )}
                >
                  <MangoFoldAvatar
                    shape={bot.shape}
                    color={bot.color}
                    eyes={bot.eyes}
                    hoverEyes={bot.hoverEyes}
                    sleeping={bot.sleeping}
                    size={46}
                    seed={`presence-${bot.id}`}
                    animated={inView && !reducedMotion}
                    interactive
                    trackPointer
                  />
                </span>
                <span
                  className={cn(
                    "border-b pb-0.5 text-[12px] leading-none transition-colors",
                    selected
                      ? "border-[#1c1c1e] font-semibold text-[#1c1c1e]"
                      : "border-transparent font-medium text-[#6e6e73] group-hover:text-[#1c1c1e]",
                  )}
                >
                  {bot.name}
                </span>
              </button>
            )
          })}
        </div>

        {/* 3D Tilt Wrapper around the Monochrome Bezel */}
        <div
          ref={tiltRef}
          className="relative mx-auto w-full will-change-transform"
          style={{ transformStyle: "preserve-3d" }}
        >
          <div
            ref={bezelRef}
            className="relative z-10 rounded-[28px] border border-[#e5e5e5] bg-[#f5f5f3] p-3 shadow-[0_32px_72px_-36px_rgba(28,28,30,0.18),0_1px_2px_rgba(28,28,30,0.04)] max-[639px]:rounded-[20px] max-[639px]:p-2"
          >
            {/* Monochrome Toolbar: Room Switcher Tabs + Dark/Light Toggle */}
            <div className="mb-2.5 flex flex-wrap items-center justify-between gap-2 px-1">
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
                        "inline-flex shrink-0 cursor-pointer items-center whitespace-nowrap rounded-full px-3.5 py-1.5 text-[12.5px] font-medium transition-colors focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-[#1c1c1e]",
                        selected
                          ? "bg-[#1c1c1e] text-[#ffffff]"
                          : "text-[#6e6e73] hover:bg-[#e5e5e5]/70 hover:text-[#1c1c1e]",
                      )}
                    >
                      {lang === "es" ? room.labelEs : room.labelEn}
                    </button>
                  )
                })}
              </div>

              <div
                role="group"
                aria-label={t("Screenshot theme", "Tema de la captura")}
                className="inline-flex shrink-0 items-center rounded-full border border-[#e5e5e5] bg-[#ffffff] p-0.5"
              >
                <button
                  type="button"
                  aria-label={t("Light preview", "Vista clara")}
                  aria-pressed={!isDarkFrame}
                  onClick={() => {
                    setShotTheme("light")
                  }}
                  className={cn(
                    "inline-flex size-7 cursor-pointer items-center justify-center rounded-full transition-colors focus-visible:outline-2 focus-visible:outline-offset-1 focus-visible:outline-[#1c1c1e]",
                    !isDarkFrame
                      ? "bg-[#1c1c1e] text-[#ffffff]"
                      : "text-[#6e6e73] hover:text-[#1c1c1e]",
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
                    "inline-flex size-7 cursor-pointer items-center justify-center rounded-full transition-colors focus-visible:outline-2 focus-visible:outline-offset-1 focus-visible:outline-[#1c1c1e]",
                    isDarkFrame
                      ? "bg-[#1c1c1e] text-[#ffffff]"
                      : "text-[#6e6e73] hover:text-[#1c1c1e]",
                  )}
                >
                  <MoonIcon className="size-3.5" />
                </button>
              </div>
            </div>

            {/* Interactive Screenshot Viewport */}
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
                "relative overflow-hidden rounded-[18px] border transition-colors duration-300 max-[639px]:rounded-[13px]",
                isDarkFrame
                  ? "border-[#1c1c1e]/15 bg-[#0e0e10] text-[#ffffff]"
                  : "border-[#e5e5e5] bg-[#ffffff] text-[#1c1c1e]",
              )}
            >
              <div className="relative aspect-[16/10] w-full overflow-hidden max-[639px]:aspect-[16/11]">
                <AnimatePresence mode="wait">
                  {activeRoom.desktop ? (
                    <motion.div
                      key={`${activeRoom.id}-${shotTheme}`}
                      initial={reducedMotion ? undefined : { opacity: 0, y: 6 }}
                      animate={{ opacity: 1, y: 0 }}
                      exit={reducedMotion ? undefined : { opacity: 0, y: -4 }}
                      transition={{ duration: 0.28, ease: [0.22, 1, 0.36, 1] }}
                      className="size-full"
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
                    </motion.div>
                  ) : (
                    <motion.div
                      key={`ios-trio-${shotTheme}`}
                      initial={reducedMotion ? undefined : { opacity: 0, y: 8 }}
                      animate={{ opacity: 1, y: 0 }}
                      exit={reducedMotion ? undefined : { opacity: 0, y: -6 }}
                      transition={{ duration: 0.3, ease: [0.22, 1, 0.36, 1] }}
                      className={cn(
                        "flex size-full flex-col items-center justify-center gap-4 px-5 py-6 sm:gap-6 sm:px-8",
                        isDarkFrame ? "bg-[#111113]" : "bg-[#f5f5f3]",
                      )}
                    >
                      <div className="text-center">
                        <p
                          className={cn(
                            "font-mono text-[10.5px] font-medium uppercase tracking-[0.08em]",
                            isDarkFrame ? "text-[#a1a1a6]" : "text-[#6e6e73]",
                          )}
                        >
                          {t("Real-time Tailscale sync", "Sincronización Tailscale en vivo")}
                        </p>
                        <p className="mt-1 text-[clamp(15px,1.7vw,22px)] font-medium tracking-[-0.02em]">
                          {t(
                            "Your bots, DMs & Fold avatars on iPhone",
                            "Tus bots, chats y avatares Fold en iPhone",
                          )}
                        </p>
                      </div>

                      <div className="flex w-full max-w-[720px] items-center justify-center gap-3 sm:gap-6">
                        {IOS_TRIO.map((screen, idx) => (
                          <figure
                            key={screen.id}
                            className={cn(
                              "flex w-[30%] max-w-[196px] flex-col items-center gap-2",
                              idx === 1 ? "z-10 scale-[1.05]" : "opacity-92",
                            )}
                          >
                            <div
                              className={cn(
                                "w-full overflow-hidden rounded-[20px] border p-1 shadow-[0_22px_48px_-18px_rgba(0,0,0,0.34)] sm:rounded-[28px] sm:p-1.5",
                                isDarkFrame
                                  ? "border-white/15 bg-[#1c1c1e]"
                                  : "border-[#d4d4d4] bg-[#ffffff]",
                              )}
                            >
                              <img
                                src={isDarkFrame ? screen.srcDark : screen.srcLight}
                                alt={lang === "es" ? screen.altEs : screen.altEn}
                                width={screen.width}
                                height={screen.height}
                                loading="lazy"
                                decoding="async"
                                className="aspect-[1206/2622] w-full rounded-[15px] object-cover sm:rounded-[21px]"
                              />
                            </div>
                            <figcaption
                              className={cn(
                                "hidden truncate text-[11px] font-medium sm:block",
                                isDarkFrame ? "text-[#a1a1a6]" : "text-[#6e6e73]",
                              )}
                            >
                              {lang === "es" ? screen.titleEs : screen.titleEn}
                            </figcaption>
                          </figure>
                        ))}
                      </div>
                    </motion.div>
                  )}
                </AnimatePresence>
              </div>
            </div>

            {/* Clean Footer Caption Bar inside Bezel — zero overlap with real UI */}
            <div className="mt-2.5 flex flex-wrap items-center justify-between gap-3 px-1.5 pb-0.5">
              <div className="min-w-0">
                <p className="text-[13.5px] font-medium tracking-[-0.01em] text-[#1c1c1e]">
                  {lang === "es" ? activeRoom.titleEs : activeRoom.titleEn}
                </p>
                <p className="mt-0.5 truncate text-[12px] text-[#6e6e73]">
                  {lang === "es" ? activeRoom.subtitleEs : activeRoom.subtitleEn}
                </p>
              </div>

              {activeRoom.id !== "ios" ? (
                <button
                  type="button"
                  onClick={() => {
                    handleSelectRoom("ios")
                  }}
                  className="inline-flex shrink-0 cursor-pointer items-center gap-1.5 rounded-full border border-[#e5e5e5] bg-[#ffffff] px-3 py-1.5 text-[12px] font-medium text-[#1c1c1e] transition-colors hover:border-[#1c1c1e]/35 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-[#1c1c1e]"
                >
                  <SmartphoneIcon className="size-3.5 text-[#6e6e73]" />
                  <span>{t("iPhone companion", "App de iPhone")}</span>
                </button>
              ) : (
                <button
                  type="button"
                  onClick={() => {
                    handleSelectRoom("home")
                  }}
                  className="inline-flex shrink-0 cursor-pointer items-center gap-1.5 rounded-full border border-[#e5e5e5] bg-[#ffffff] px-3 py-1.5 text-[12px] font-medium text-[#1c1c1e] transition-colors hover:border-[#1c1c1e]/35 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-[#1c1c1e]"
                >
                  <span>{t("Back to desktop", "Volver al escritorio")}</span>
                </button>
              )}
            </div>
          </div>
        </div>

        {/* Bottom Pulsing Monochrome CTA */}
        <div className="relative z-20 mx-auto mt-10 flex w-fit max-w-full flex-col items-center justify-center">
          <div className="relative rounded-[26px] border border-[#e5e5e5] bg-[#ffffff] p-2.5 shadow-[0_20px_50px_-24px_rgba(28,28,30,0.16)] sm:rounded-full sm:p-3">
            <div aria-hidden="true" className="pointer-events-none absolute inset-0">
              {RING_DELAYS.map((delay) => (
                <span
                  key={delay}
                  className="mh-cta-ring absolute inset-0 rounded-[26px] border border-[rgba(28,28,30,0.16)] sm:rounded-full"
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
                variant="default"
                size="md"
              >
                {t("Download Latest Release", "Descargar última versión")}
              </LoopsiiButton>

              <a
                href={TESTFLIGHT_URL}
                target="_blank"
                rel="noreferrer noopener"
                className="inline-flex min-h-[46px] items-center justify-center gap-2 whitespace-nowrap rounded-full border border-[#e5e5e5] bg-[#f5f5f3] px-5 py-2.5 text-[14.5px] font-medium text-[#1c1c1e] transition-colors hover:border-[#1c1c1e]/35 hover:bg-[#ededeb] focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-[#1c1c1e]"
              >
                <AppleIcon className="size-4 shrink-0" />
                <span>{t("iPhone TestFlight", "iPhone en TestFlight")}</span>
              </a>
            </div>
          </div>
        </div>
      </div>
    </section>
  )
}
