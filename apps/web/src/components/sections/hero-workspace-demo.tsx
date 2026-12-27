import { useRef, type KeyboardEvent, type ReactNode } from "react"
import { AnimatePresence, motion } from "motion/react"
import { Bell } from "@/components/animate-ui/icons/bell"
import { Eye } from "@/components/animate-ui/icons/eye"
import { Layers } from "@/components/animate-ui/icons/layers"
import { Sparkles } from "@/components/animate-ui/icons/sparkles"
import { Terminal } from "@/components/animate-ui/icons/terminal"
import { BookIcon, PlugIcon, SmartphoneIcon } from "@/components/icons/brand-icons"
import { DesktopFrame, PhoneFrame } from "@/components/ui/device-frames"
import { FeatureBadge } from "@/components/ui/feature-badge"
import {
  DESKTOP_SCREENSHOTS,
  IOS_SCREENS,
  IOS_SCREENSHOTS,
  type BadgeTone,
  type HeroTabId,
  type ScreenshotAsset,
} from "@/data/homepage"
import { cn } from "@/lib/cn"

interface HeroTabSpec {
  readonly id: HeroTabId
  readonly label: string
  readonly tone: BadgeTone
  readonly icon: ReactNode
  readonly desktop?: ScreenshotAsset
  readonly companionIos: ScreenshotAsset
}

const DEFAULT_HERO_TAB: HeroTabSpec = {
  id: "workspace",
  label: "Chief & Agents",
  tone: "orange",
  icon: <Terminal size={12} />,
  desktop: DESKTOP_SCREENSHOTS.workspace,
  companionIos: IOS_SCREENS.agents,
}

const HERO_TABS: readonly HeroTabSpec[] = [
  DEFAULT_HERO_TAB,
  {
    id: "bots",
    label: "Bots & Groups",
    tone: "violet",
    icon: <Layers size={12} />,
    desktop: DESKTOP_SCREENSHOTS.bots,
    companionIos: IOS_SCREENS.groupChat,
  },
  {
    id: "journeys",
    label: "Journeys",
    tone: "amber",
    icon: <Eye size={12} />,
    desktop: DESKTOP_SCREENSHOTS.journeys,
    companionIos: IOS_SCREENS.bots,
  },
  {
    id: "watchers",
    label: "Watchers",
    tone: "rose",
    icon: <Bell size={12} />,
    desktop: DESKTOP_SCREENSHOTS.watchers,
    companionIos: IOS_SCREENS.botChat,
  },
  {
    id: "connectors",
    label: "Connectors",
    tone: "emerald",
    icon: <PlugIcon className="size-3" />,
    desktop: DESKTOP_SCREENSHOTS.connectors,
    companionIos: IOS_SCREENS.providers,
  },
  {
    id: "learning",
    label: "Memory & Wiki",
    tone: "fuchsia",
    icon: <BookIcon className="size-3" />,
    desktop: DESKTOP_SCREENSHOTS.learning,
    companionIos: IOS_SCREENS.botChat,
  },
  {
    id: "ios",
    label: "iPhone App",
    tone: "sky",
    icon: <SmartphoneIcon className="size-3" />,
    companionIos: IOS_SCREENS.agents,
  },
]

const DESKTOP_GALLERY: readonly ScreenshotAsset[] = [
  DESKTOP_SCREENSHOTS.workspace,
  DESKTOP_SCREENSHOTS.bots,
  DESKTOP_SCREENSHOTS.journeys,
  DESKTOP_SCREENSHOTS.watchers,
  DESKTOP_SCREENSHOTS.connectors,
  DESKTOP_SCREENSHOTS.learning,
]

const IOS_HERO_TRIO: readonly ScreenshotAsset[] = [
  IOS_SCREENS.agents,
  IOS_SCREENS.groupChat,
  IOS_SCREENS.providers,
]

interface HeroWorkspaceDemoProps {
  readonly activeTab: HeroTabId
  readonly onSelectTab: (tab: HeroTabId) => void
  readonly onInspect: (items: readonly ScreenshotAsset[], index?: number) => void
}

export function HeroWorkspaceDemo({
  activeTab,
  onSelectTab,
  onInspect,
}: HeroWorkspaceDemoProps) {
  const tabRefs = useRef<Record<string, HTMLButtonElement | null>>({})
  const current = HERO_TABS.find((t) => t.id === activeTab) ?? DEFAULT_HERO_TAB
  const desktopAsset = current.desktop
  const desktopIndex = desktopAsset
    ? DESKTOP_GALLERY.findIndex((item) => item.id === desktopAsset.id)
    : 0

  const handleTabKeyDown = (event: KeyboardEvent<HTMLButtonElement>, index: number) => {
    let nextIndex: number | null = null
    if (event.key === "ArrowRight") nextIndex = (index + 1) % HERO_TABS.length
    else if (event.key === "ArrowLeft") nextIndex = (index - 1 + HERO_TABS.length) % HERO_TABS.length
    else if (event.key === "Home") nextIndex = 0
    else if (event.key === "End") nextIndex = HERO_TABS.length - 1
    if (nextIndex === null) return
    event.preventDefault()
    const nextTab = HERO_TABS[nextIndex]
    if (!nextTab) return
    onSelectTab(nextTab.id)
    tabRefs.current[nextTab.id]?.focus()
  }

  return (
    <motion.div
      id="workspace-demo"
      initial={{ opacity: 0, y: 20 }}
      animate={{ opacity: 1, y: 0 }}
      transition={{ duration: 0.55, delay: 0.16, ease: [0.22, 1, 0.36, 1] }}
      className="mx-auto mt-10 w-full max-w-7xl px-5 sm:mt-14 sm:px-8"
    >
      <div className="mb-4 flex flex-wrap items-center justify-between gap-3">
        <div
          role="tablist"
          aria-label="Mango Harness real app views"
          className="flex flex-wrap items-center gap-1.5"
        >
          {HERO_TABS.map((tab, index) => {
            const active = activeTab === tab.id
            return (
              <button
                key={tab.id}
                ref={(el) => {
                  tabRefs.current[tab.id] = el
                }}
                id={"hero-tab-" + tab.id}
                role="tab"
                type="button"
                aria-selected={active}
                aria-controls="hero-tabpanel"
                tabIndex={active ? 0 : -1}
                onKeyDown={(event) => {
                  handleTabKeyDown(event, index)
                }}
                onClick={() => {
                  onSelectTab(tab.id)
                }}
                className={cn(
                  "relative flex cursor-pointer items-center gap-2 rounded-full px-3.5 py-1.5 text-xs font-medium transition-colors",
                  active
                    ? "text-foreground"
                    : "text-muted-foreground hover:text-foreground",
                )}
              >
                {active ? (
                  <motion.span
                    layoutId="hero-tab-pill"
                    transition={{ type: "spring", stiffness: 460, damping: 36 }}
                    className="absolute inset-0 rounded-full bg-card shadow-(--custom-shadow) ring-1 ring-border/70"
                  />
                ) : null}
                <span className="relative z-10 flex items-center gap-2">
                  <FeatureBadge tone={tab.tone} className="size-4">
                    {tab.icon}
                  </FeatureBadge>
                  <span>{tab.label}</span>
                </span>
              </button>
            )
          })}
        </div>

        <button
          type="button"
          onClick={() => {
            if (desktopAsset) {
              onInspect(DESKTOP_GALLERY, Math.max(0, desktopIndex))
            } else {
              onInspect(IOS_SCREENSHOTS, 0)
            }
          }}
          className="hidden cursor-pointer items-center gap-1.5 rounded-full border border-border/70 bg-card/80 px-3 py-1.5 text-xs text-muted-foreground transition-colors hover:text-foreground sm:inline-flex"
        >
          <Sparkles size={13} />
          <span>Inspect full size</span>
        </button>
      </div>

      <div
        id="hero-tabpanel"
        role="tabpanel"
        aria-labelledby={"hero-tab-" + current.id}
        className="relative rounded-3xl bg-muted/45 p-2.5 shadow-(--custom-shadow) ring-1 ring-border/60 sm:p-4"
      >
        <AnimatePresence mode="wait" initial={false}>
          {desktopAsset ? (
            <motion.div
              key={desktopAsset.id}
              initial={{ opacity: 0, y: 6 }}
              animate={{ opacity: 1, y: 0 }}
              exit={{ opacity: 0, y: -6 }}
              transition={{ duration: 0.2, ease: "easeOut" }}
              className="relative"
            >
              <DesktopFrame
                asset={desktopAsset}
                priority={activeTab === "workspace"}
                onInspect={(asset) => {
                  const idx = DESKTOP_GALLERY.findIndex((item) => item.id === asset.id)
                  onInspect(DESKTOP_GALLERY, Math.max(0, idx))
                }}
              />

              <div className="hidden md:block md:absolute md:-right-2 md:-bottom-4 md:z-20 md:w-[172px] lg:w-[205px] xl:w-[232px]">
                <PhoneFrame
                  asset={current.companionIos}
                  priority={activeTab === "workspace"}
                  onInspect={(asset) => {
                    const idx = IOS_SCREENSHOTS.findIndex((item) => item.id === asset.id)
                    onInspect(IOS_SCREENSHOTS, Math.max(0, idx))
                  }}
                />
                <button
                  type="button"
                  onClick={() => {
                    onSelectTab("ios")
                  }}
                  className="mt-2 ml-auto flex cursor-pointer items-center gap-1.5 rounded-full bg-card/95 px-2.5 py-1 text-[11px] font-medium text-foreground shadow-md ring-1 ring-border/70 backdrop-blur-md transition-colors hover:bg-card"
                >
                  <SmartphoneIcon className="size-3 text-sky-500" />
                  <span>iPhone · {current.companionIos.title}</span>
                </button>
              </div>

              <div className="mt-3 flex items-center gap-3 rounded-2xl bg-card/85 p-3 ring-1 ring-border/60 md:hidden">
                <div className="w-16 shrink-0">
                  <PhoneFrame
                    asset={current.companionIos}
                    priority={activeTab === "workspace"}
                    onInspect={(asset) => {
                      const idx = IOS_SCREENSHOTS.findIndex((item) => item.id === asset.id)
                      onInspect(IOS_SCREENSHOTS, Math.max(0, idx))
                    }}
                  />
                </div>
                <div className="min-w-0 flex-1">
                  <div className="flex items-center gap-1.5 text-xs font-medium text-foreground">
                    <SmartphoneIcon className="size-3.5 text-sky-500" />
                    <span>Mango Harness for iPhone</span>
                  </div>
                  <p className="mt-0.5 text-xs text-muted-foreground">
                    {current.companionIos.title} · {current.companionIos.subtitle}
                  </p>
                </div>
                <button
                  type="button"
                  onClick={() => {
                    onSelectTab("ios")
                  }}
                  className="shrink-0 cursor-pointer rounded-full bg-secondary px-3 py-1.5 text-xs font-medium text-secondary-foreground"
                >
                  All iOS
                </button>
              </div>
            </motion.div>
          ) : (
            <motion.div
              key="hero-ios-trio"
              initial={{ opacity: 0, y: 6 }}
              animate={{ opacity: 1, y: 0 }}
              exit={{ opacity: 0, y: -6 }}
              transition={{ duration: 0.2, ease: "easeOut" }}
              className="rounded-2xl bg-[#0d0d0d] px-4 py-7 ring-1 ring-white/10 sm:px-8 sm:py-10"
            >
              <div className="grid grid-cols-1 items-start justify-items-center gap-6 sm:grid-cols-3 sm:gap-5 lg:gap-8">
                {IOS_HERO_TRIO.map((screen) => {
                  const fullIndex = IOS_SCREENSHOTS.findIndex((item) => item.id === screen.id)
                  return (
                    <div
                      key={screen.id}
                      className="flex w-full max-w-[240px] flex-col items-center"
                    >
                      <PhoneFrame
                        asset={screen}
                        onInspect={() => {
                          onInspect(IOS_SCREENSHOTS, Math.max(0, fullIndex))
                        }}
                      />
                      <p className="mt-3 text-center text-xs font-medium text-neutral-100">
                        {screen.title}
                      </p>
                      <p className="mt-0.5 text-center font-mono text-[11px] text-neutral-400">
                        {screen.subtitle}
                      </p>
                    </div>
                  )
                })}
              </div>
            </motion.div>
          )}
        </AnimatePresence>

        <div className="mt-3 flex flex-wrap items-center justify-between gap-2 px-1.5 pb-0.5 md:pr-56 lg:pr-64">
          <div className="min-w-0">
            <p className="text-xs font-medium text-foreground">
              {desktopAsset
                ? desktopAsset.title
                : "Native SwiftUI iPhone companion synced over Tailscale"}
            </p>
            <p className="mt-0.5 text-xs text-muted-foreground">
              {desktopAsset
                ? desktopAsset.caption
                : "Pair with a one-time QR code from Settings. No accounts, no central server, same real-time workspace state."}
            </p>
          </div>
          <span className="font-mono text-[11px] text-muted-foreground">
            {desktopAsset ? desktopAsset.subtitle : "SwiftUI · Tailscale"}
          </span>
        </div>
      </div>
    </motion.div>
  )
}
