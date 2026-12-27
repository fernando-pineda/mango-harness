import { Bell } from "@/components/animate-ui/icons/bell"
import { Eye } from "@/components/animate-ui/icons/eye"
import { Globe } from "@/components/animate-ui/icons/globe"
import { Layers } from "@/components/animate-ui/icons/layers"
import { Sparkles } from "@/components/animate-ui/icons/sparkles"
import { Terminal } from "@/components/animate-ui/icons/terminal"
import { BookIcon, PlugIcon, SmartphoneIcon } from "@/components/icons/brand-icons"
import { FeatureShowcase } from "@/components/sections/feature-showcase"
import { DESKTOP_SCREENSHOTS, type HeroTabId, type ScreenshotAsset } from "@/data/homepage"

interface FeatureSectionProps {
  readonly onInspectTab: (tab: HeroTabId) => void
  readonly onInspect: (items: readonly ScreenshotAsset[], index?: number) => void
}

export function FeatureChief(props: FeatureSectionProps) {
  return (
    <FeatureShowcase
      {...props}
      id="chief"
      heading="One Chief, thin daemon, every provider"
      body="Talk to your Chief using #project folders. Chief dispatches work to deployed agents running in isolated git worktrees through a thin Rust daemon (mango-harnessd) that never patches provider harnesses or injects hidden hooks. Run Claude Code, Codex, Antigravity, and OpenCode — including Nexus Auto via OpenCode — with live usage windows and silent lockstep updates."
      ctaLabel="Inspect Chief & agents"
      chips={[
        { label: "Chief & Agents", tab: "workspace", tone: "orange", icon: <Terminal size={11} /> },
        { label: "Connectors", tab: "connectors", tone: "emerald", icon: <PlugIcon className="size-2.5" /> },
        { label: "iPhone App", tab: "ios", tone: "sky", icon: <SmartphoneIcon className="size-2.5" /> },
      ]}
      views={[
        { id: "workspace", label: "Chief & deployed agents", asset: DESKTOP_SCREENSHOTS.workspace },
        { id: "providers", label: "Providers & usage", asset: DESKTOP_SCREENSHOTS.providers },
        { id: "groups", label: "Agent groups", asset: DESKTOP_SCREENSHOTS.groups },
      ]}
    />
  )
}

export function FeatureBots(props: FeatureSectionProps) {
  return (
    <FeatureShowcase
      {...props}
      id="bots"
      heading="Reusable agents, groups, and scheduled bots"
      body="Save reusable specialist agents with custom shapes, colors, 16 idle eye expressions, provider defaults, and instructions. Coordinate multi-agent groups under a Group Chief, or run persistent bots and bot groups with @mentions, dedicated memory, and recurring interval, daily, weekly, or monthly tasks."
      ctaLabel="Inspect Bots & Groups"
      chips={[
        { label: "Bots & Groups", tab: "bots", tone: "violet", icon: <Layers size={11} /> },
        { label: "Chief & Agents", tab: "workspace", tone: "orange", icon: <Terminal size={11} /> },
      ]}
      views={[
        { id: "bots", label: "Bot groups", asset: DESKTOP_SCREENSHOTS.bots },
        { id: "schedules", label: "Recurring tasks", asset: DESKTOP_SCREENSHOTS.schedules },
        { id: "agents", label: "Reusable agents", asset: DESKTOP_SCREENSHOTS.agents },
      ]}
    />
  )
}

export function FeatureJourneys(props: FeatureSectionProps) {
  return (
    <FeatureShowcase
      {...props}
      id="journeys"
      heading="Review UI journeys and live agent browsers"
      body="Agents publish real Light and Dark UI captures as Journeys. Pin numbered comments on any screen and every thread routes straight back to the author agent. On Linux hosts, bundled voxl streams each agent's Chromium display over H.264 with one shared profile and one-click Take control."
      ctaLabel="Inspect Journeys"
      chips={[
        { label: "Journeys", tab: "journeys", tone: "amber", icon: <Eye size={11} /> },
        { label: "Live browser", tab: "journeys", tone: "emerald", icon: <Globe size={11} /> },
      ]}
      views={[
        { id: "journeys", label: "Journey viewer", asset: DESKTOP_SCREENSHOTS.journeys },
        { id: "browser", label: "Live agent browser", asset: DESKTOP_SCREENSHOTS.browser },
      ]}
    />
  )
}

export function FeatureWatchers(props: FeatureSectionProps) {
  return (
    <FeatureShowcase
      {...props}
      id="watchers"
      heading="Watchers and one global connector gateway"
      body="Event-driven Watchers monitor Slack channels, Sentry errors, or webhooks, debounce bursts, and run lightweight triage with your rules before waking Chief. One bundled MCPJungle gateway connects Slack, GitHub, Linear, Jira, Notion, Calendar, Gmail, Postgres, or any custom MCP server for Chief and every agent, with full per-tool toggles."
      ctaLabel="Inspect Watchers"
      chips={[
        { label: "Watchers", tab: "watchers", tone: "rose", icon: <Bell size={11} /> },
        { label: "Connectors", tab: "connectors", tone: "emerald", icon: <PlugIcon className="size-2.5" /> },
      ]}
      views={[
        { id: "watchers", label: "Event watchers", asset: DESKTOP_SCREENSHOTS.watchers },
        { id: "connectors", label: "MCPJungle connectors", asset: DESKTOP_SCREENSHOTS.connectors },
      ]}
    />
  )
}

export function FeatureLearning(props: FeatureSectionProps) {
  return (
    <FeatureShowcase
      {...props}
      id="learning"
      heading="Self-learning Memories and project Wiki"
      body="After each finished task, a configurable lightweight provider reviews the work in read-only isolation without blocking chat. Verified architectural decisions, lessons, and avoided mistakes are automatically distilled into Memories and per-project Wiki so your Chief and agents get sharper on every task."
      ctaLabel="Inspect Memory & Wiki"
      chips={[
        { label: "Memory & Wiki", tab: "learning", tone: "fuchsia", icon: <BookIcon className="size-2.5" /> },
        { label: "Self-learning", tab: "learning", tone: "amber", icon: <Sparkles size={11} /> },
      ]}
      views={[
        { id: "learning", label: "Memories & Wiki", asset: DESKTOP_SCREENSHOTS.learning },
      ]}
    />
  )
}
