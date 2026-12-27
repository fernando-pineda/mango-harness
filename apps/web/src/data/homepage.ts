export type HeroTabId =
  | "workspace"
  | "bots"
  | "journeys"
  | "watchers"
  | "connectors"
  | "learning"
  | "ios"

export type BadgeTone =
  | "orange"
  | "emerald"
  | "violet"
  | "sky"
  | "amber"
  | "fuchsia"
  | "rose"

export interface ScreenshotAsset {
  readonly id: string
  readonly srcDark: string
  readonly srcLight: string
  readonly width: number
  readonly height: number
  readonly title: string
  readonly subtitle: string
  readonly caption: string
  readonly alt: string
}

interface FaqItem {
  readonly question: string
  readonly answer: string
}

export const GITHUB_URL = "https://github.com/fernando-pineda/mango-harness"
export const RELEASES_URL = "https://github.com/fernando-pineda/mango-harness/releases/latest"
export const ALL_RELEASES_URL = "https://github.com/fernando-pineda/mango-harness/releases"
export const DOCS_URL = "https://github.com/fernando-pineda/mango-harness/blob/main/docs/architecture.md"
export const DAEMON_DOCS_URL = "https://github.com/fernando-pineda/mango-harness/blob/main/docs/daemon.md"
export const CONNECTORS_DOCS_URL = "https://github.com/fernando-pineda/mango-harness/blob/main/docs/connectors.md"
export const TESTFLIGHT_URL = "https://testflight.apple.com/join/8fYm1BuX"

const DESKTOP_SIZE = { width: 3024, height: 1964 } as const
const IOS_SIZE = { width: 1206, height: 2622 } as const

type ScreenshotCopy = Pick<ScreenshotAsset, "title" | "subtitle" | "caption" | "alt">

export function assetSrc(asset: ScreenshotAsset, dark: boolean): string {
  return dark ? asset.srcDark : asset.srcLight
}

function desktopAsset(name: string, copy: ScreenshotCopy): ScreenshotAsset {
  return {
    id: "desktop-" + name,
    srcDark: "/screenshots/desktop-" + name + "-dark.webp",
    srcLight: "/screenshots/desktop-" + name + "-light.webp",
    ...DESKTOP_SIZE,
    ...copy,
  }
}

function iosAsset(name: string, copy: ScreenshotCopy): ScreenshotAsset {
  return {
    id: "ios-" + name,
    srcDark: "/screenshots/ios-" + name + "-dark.webp",
    srcLight: "/screenshots/ios-" + name + "-light.webp",
    ...IOS_SIZE,
    ...copy,
  }
}

export const DESKTOP_SCREENSHOTS = {
  workspace: desktopAsset("workspace", {
    title: "Chief & deployed agents",
    subtitle: "Chief · Live worktrees · Multi-provider",
    caption:
      "Talk to Chief using #project folders. Chief dispatches work to isolated git worktrees while you follow every deployed agent, live checklist, and group in the same window.",
    alt: "Mango Harness desktop showing the Chief chat on the left, deployed agent Nori executing steps in the center, and the Bots and Deployed agents sidebar on the right",
  }),
  providers: desktopAsset("providers", {
    title: "Providers & live usage windows",
    subtitle: "Claude Code · Codex · Antigravity · OpenCode",
    caption:
      "Run your existing coding CLIs untouched with live usage windows for supported providers. Use Claude Code, Codex, Antigravity, OpenCode — including Nexus Auto via OpenCode — and ZCode.",
    alt: "Mango Harness Settings Providers panel showing Claude Code, Antigravity, Codex, OpenCode, and ZCode with live availability and usage bars",
  }),
  groups: desktopAsset("groups", {
    title: "Coordinated agent groups",
    subtitle: "Group Chief · Nested specialists",
    caption:
      "Organize deployed agents into a group led by a Group Chief. Every specialist reports back into one thread while its worktree status stays nested in the sidebar.",
    alt: "Mango Harness desktop showing a coordinated agent group chat with Reviewer, UI designer, and Milo reporting under their Group Chief",
  }),
  bots: desktopAsset("bots", {
    title: "Persistent bots & bot groups",
    subtitle: "Supervisors · @mentions · Scheduled runs",
    caption:
      "Run always-on bots and multi-bot groups with a supervisor, @mentions, dedicated memory, and scheduled runs that report into the same synced conversation.",
    alt: "Mango Harness desktop showing the Growth bot group chat with Sol supervising, @Vera and @Mateo mention autocomplete, and pinned bot groups in the sidebar",
  }),
  schedules: desktopAsset("schedules", {
    title: "Scheduled recurring tasks",
    subtitle: "Interval · Daily · Weekly · Monthly",
    caption:
      "Track every recurring task across your bots and groups ordered by next run, toggle schedules on or off, and trigger any run immediately.",
    alt: "Mango Harness desktop Recurring tasks modal listing scheduled bot and group tasks for Today, Tomorrow, Upcoming, and Paused",
  }),
  agents: desktopAsset("agents", {
    title: "Reusable agent templates",
    subtitle: "Custom avatars · 16 eye expressions · Provider",
    caption:
      "Save specialist agent templates with custom shapes, colors, 16 idle eye expressions, provider and model defaults, and plain-text instructions ready to dispatch by name.",
    alt: "Mango Harness Settings Add agent dialog showing the avatar shape picker, 16 eye expression ring, color swatches, provider selector, and instructions field",
  }),
  journeys: desktopAsset("journeys", {
    title: "UI journey review canvas",
    subtitle: "Light & Dark captures · Pinned comments",
    caption:
      "Inspect real Light and Dark screen captures published by your agents. Pin numbered comments directly on any frame and reply in threads that route straight back to the author agent.",
    alt: "Mango Harness desktop Journeys viewer showing four screens in a review flow with a numbered comment pin and threaded replies from the owner and Chief",
  }),
  browser: desktopAsset("browser", {
    title: "Live agent browser with takeover",
    subtitle: "Native H.264 stream · Shared profile · Take control",
    caption:
      "Bundled voxl streams each agent's Chromium display natively into a GPU texture with one shared persistent profile. Click Take control anytime and hand it right back.",
    alt: "Mango Harness desktop full-screen live agent browser view showing Nico's active page with the Take control button in the toolbar",
  }),
  watchers: desktopAsset("watchers", {
    title: "Event-driven watchers",
    subtitle: "Sentry · Slack · Webhooks · Lightweight triage",
    caption:
      "Monitor external sources like Sentry or Slack channels with debounce, event filters, custom instructions, and lightweight triage before notifying Chief.",
    alt: "Mango Harness Settings Watchers view showing an active Sentry watcher with event filters, debounce, triage provider, routing rule, and custom instructions",
  }),
  connectors: desktopAsset("connectors", {
    title: "Global MCPJungle connectors",
    subtitle: "One local gateway · Per-tool toggles",
    caption:
      "One self-hosted MCPJungle endpoint shared by Chief and every deployed agent. Connect Slack, GitHub, Linear, Jira, Notion, Calendar, Gmail, Sentry, Postgres, or any custom MCP server with full per-tool control.",
    alt: "Mango Harness Settings Connectors view showing the global MCPJungle endpoint with connected Slack, GitHub, Google Calendar, and Gmail servers alongside Linear, Jira, Notion, Sentry, Postgres, and Custom MCP in the catalog",
  }),
  learning: desktopAsset("learning", {
    title: "Self-learning Memories & Wiki",
    subtitle: "Background review · Read-only isolation",
    caption:
      "After each finished task, a configurable lightweight provider reviews the work in read-only isolation and distills decisions, lessons, and avoided mistakes into Memories and project Wiki.",
    alt: "Mango Harness desktop Learning popover open above the Chief composer showing saved Memories with avoided mistakes and lessons per project",
  }),
}

export const IOS_SCREENS = {
  agents: iosAsset("agents", {
    title: "Deployed agents & groups",
    subtitle: "Anthropic · Google · OpenAI · OpenCode",
    caption:
      "Monitor every deployed agent and group live from your iPhone, see which provider runs each task, and jump into any conversation.",
    alt: "Mango Harness iPhone app showing the Deployed agents sheet with active tasks across OpenAI, Google, Anthropic, OpenCode, and agent groups",
  }),
  bots: iosAsset("bots", {
    title: "Bots & scheduled runs",
    subtitle: "Pinned groups · Next run timers",
    caption:
      "Browse your persistent bots and bot groups with upcoming schedule timers and instant push notifications when a bot needs your decision.",
    alt: "Mango Harness iPhone app showing the Bots tab with Growth and Product bot groups and upcoming scheduled run times",
  }),
  botChat: iosAsset("bot-chat", {
    title: "Persistent bot chat",
    subtitle: "Chat · Scheduled · Memory",
    caption:
      "Review scheduled recaps, ask follow-up questions, and inspect a bot's schedules and saved memory right from your phone.",
    alt: "Mango Harness iPhone app showing a chat with the Sol growth analyst bot including a completed Morning recap task and follow-up reply",
  }),
  groupChat: iosAsset("group-chat", {
    title: "Multi-bot group chat",
    subtitle: "Supervisor · @mentions · Live activity",
    caption:
      "Mention specialists with @ inside a group chat and watch each bot respond in real time with synced state across iPhone and desktop.",
    alt: "Mango Harness iPhone app showing the Growth bot group chat with Sol supervising, @Vera and @Mateo mentions, and a live editing indicator",
  }),
  providers: iosAsset("providers", {
    title: "Providers & usage windows",
    subtitle: "Availability & reset windows",
    caption:
      "Check live provider availability and usage windows for supported providers across Claude Code, Antigravity, Codex, and OpenCode directly on iPhone.",
    alt: "Mango Harness iPhone app Settings Providers view showing Anthropic, Google, OpenAI, and OpenCode with availability status and usage bars",
  }),
}

export const IOS_SCREENSHOTS: readonly [ScreenshotAsset, ...ScreenshotAsset[]] = [
  IOS_SCREENS.agents,
  IOS_SCREENS.groupChat,
  IOS_SCREENS.botChat,
  IOS_SCREENS.bots,
  IOS_SCREENS.providers,
]

export const FAQ_ITEMS: readonly FaqItem[] = [
  {
    question: "What is Mango Harness?",
    answer:
      "Mango Harness is a self-hosted workspace where you talk to one main agent (the Chief) and the Chief routes work to deployed agents per #project folder. A thin Rust daemon (mango-harnessd) keeps one event-sourced workspace in sync across the native Rune desktop app, the SwiftUI iPhone app, and the mh CLI.",
  },
  {
    question: "What makes the daemon 'thin'?",
    answer:
      "mango-harnessd only handles device sync, session persistence, and routing commands to domain services. It never patches provider harnesses, never injects hidden hooks or prompts, and runs your installed CLIs directly. Client, daemon, voxl, and mcpjungle update together in lockstep from one signed bundle.",
  },
  {
    question: "Which coding providers work with Mango Harness?",
    answer:
      "Mango Harness runs Claude Code (Anthropic), Codex (OpenAI), Antigravity (Google), OpenCode — including Nexus Auto via OpenCode — and ZCode. You sign in with each CLI on your machine, credentials stay local, and Mango Harness tracks live usage windows for supported providers automatically.",
  },
  {
    question: "How do macOS, Linux, and iPhone connect?",
    answer:
      "On macOS, the signed Apple Silicon .dmg bundles Mango Harness.app together with the local mango-harnessd daemon, mh CLI, and mcpjungle so you can drag to Applications and start immediately. On Linux, run mango-harnessd on your workstation or VPS (with optional voxl browser streaming). Pair the iPhone app from TestFlight with a one-time QR code or link over your private Tailscale network — no accounts and no central server.",
  },
  {
    question: "What are reusable agents, groups, and persistent bots?",
    answer:
      "Reusable agents are saved templates with custom avatars, provider/model defaults, and instructions you can dispatch by name. Groups let a Group Chief coordinate multiple deployed specialists in one thread. Persistent bots and bot groups stay alive with their own memory, @mentions, and scheduled recurring tasks (interval, daily, weekly, or monthly).",
  },
  {
    question: "How do Watchers and Connectors work?",
    answer:
      "Watchers listen to external sources like Slack channels, Sentry errors, or webhooks, debounce bursts, and run lightweight triage with your custom instructions before notifying Chief. Connectors run through one self-hosted MCPJungle gateway shared by Chief and every agent, with full per-tool toggles controlled by you and zero hardcoded tool blocklists.",
  },
  {
    question: "How do Journeys and Self-learning Memories & Wiki work?",
    answer:
      "Agents publish Light and Dark UI captures as Journeys where every pinned comment routes straight back to the author agent. In the background, a configurable lightweight provider reviews completed tasks in read-only isolation and enriches Memories (decisions, lessons, avoided mistakes) and per-project Wiki without blocking chat.",
  },
  {
    question: "Is Mango Harness self-hosted?",
    answer:
      "Yes. Mango Harness runs entirely on your own Mac or Linux machine with no central cloud or accounts. Your conversations, files, provider credentials, and connectors stay on your hardware.",
  },
]

export function answerMangoQuestion(rawQuery: string): string {
  const q = rawQuery.toLowerCase()
  if (/\b(ios|iphone|mobile|testflight|phone)\b/.test(q)) {
    return "The native SwiftUI iPhone companion is available on public TestFlight (testflight.apple.com/join/8fYm1BuX). Pair it with a one-time QR code from Settings over Tailscale — no accounts or central server. It syncs Chief chat, deployed agents, bots, groups, journeys, live browsers, and push notifications."
  }
  if (/\b(nexus|opencode|claude|codex|antigravity|providers?|models?)\b/.test(q)) {
    return "Mango Harness supports Claude Code (Anthropic), Codex (OpenAI), Antigravity (Google), OpenCode (including Nexus Auto via OpenCode), and ZCode. Each CLI runs untouched with your local sign-in, and Mango Harness tracks live usage windows for supported providers."
  }
  if (/\b(dmg|mac|macos|linux|install|download|daemon)\b/.test(q)) {
    return "Download the signed macOS Apple Silicon .dmg (includes the local mango-harnessd daemon inside Mango Harness.app) or the Linux x86_64 release from GitHub Releases at github.com/fernando-pineda/mango-harness/releases/latest."
  }
  if (/\b(tailscale|pair|pairing|sync|network)\b/.test(q)) {
    return "Every client connects to your own mango-harnessd daemon over one event-sourced WebSocket inside your private Tailscale tailnet (or HTTPS reverse proxy). Pair your iPhone in seconds with a one-time QR code or link from Settings."
  }
  if (/\b(bots?|groups?|schedul\w*|recurring|reusable)\b/.test(q)) {
    return "Save reusable agent templates with custom shapes, colors, 16 idle eye expressions, and instructions. Run coordinated Groups with a Group Chief, or keep persistent Bots and Bot Groups with @mentions, dedicated memory, and interval, daily, weekly, or monthly scheduled tasks."
  }
  if (/\b(watchers?|slack|sentry|webhooks?)\b/.test(q)) {
    return "Watchers monitor external sources like Slack channels, Sentry errors, or webhooks, debounce incoming bursts, and run a lightweight triage session with your custom instructions before escalating actionable items to Chief."
  }
  if (/\b(connectors?|mcp|mcpjungle|tools?)\b/.test(q)) {
    return "Connectors run through one bundled, self-hosted MCPJungle gateway shared by Chief and every deployed agent. Connect Slack, GitHub, Linear, Jira, Notion, Calendar, Gmail, Sentry, Postgres, or any custom MCP server and enable or disable individual tools freely."
  }
  if (/\b(journeys?|review|screenshots?|comments?)\b/.test(q)) {
    return "Agents publish Light and Dark UI screen captures as Journeys. You pin comments directly on any frame, and every comment or reply routes straight back to the author agent in its active session."
  }
  if (/\b(browser|voxl|chrome|chromium)\b/.test(q) || q.includes("take control")) {
    return "On Linux hosts, bundled voxl streams each agent's Chromium display over H.264 natively into a GPU texture on desktop and VideoToolbox on iPhone. Agents share one persistent profile, and you can click Take control and release it anytime."
  }
  if (/\b(memory|memories|wiki|learn\w*)\b/.test(q)) {
    return "Self-learning runs a configurable lightweight provider in read-only isolation after finished tasks, automatically distilling verified decisions, lessons, and avoided mistakes into Memories and per-project Wiki without blocking chat."
  }
  if (/\b(price|pricing|cost|free|self-hosted|license)\b/.test(q) || q.includes("open source")) {
    return "Mango Harness is self-hosted on your own Mac or Linux machine (github.com/fernando-pineda/mango-harness). There are no accounts and no central cloud storing your conversations or code."
  }
  return "Mango Harness pairs a thin Rust daemon (mango-harnessd) with a native Rune desktop app for macOS and Linux and a SwiftUI iPhone companion over Tailscale. Talk to one Chief, dispatch agents across Claude Code, Codex, Antigravity, and OpenCode (including Nexus Auto), and manage bots, groups, journeys, watchers, connectors, and self-learning memory."
}
