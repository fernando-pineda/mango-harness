export const GITHUB_URL = "https://github.com/fernando-pineda/mango-harness"
export const RELEASES_URL = "https://github.com/fernando-pineda/mango-harness/releases/latest"
export const ALL_RELEASES_URL = "https://github.com/fernando-pineda/mango-harness/releases"
export const DOCS_URL = "https://github.com/fernando-pineda/mango-harness/blob/main/docs/architecture.md"
export const DAEMON_DOCS_URL = "https://github.com/fernando-pineda/mango-harness/blob/main/docs/daemon.md"
export const CONNECTORS_DOCS_URL = "https://github.com/fernando-pineda/mango-harness/blob/main/docs/connectors.md"
export const TESTFLIGHT_URL = "https://testflight.apple.com/join/8fYm1BuX"

export interface ScreenshotAsset {
  readonly id: string
  readonly srcDark: string
  readonly srcLight: string
  readonly width: number
  readonly height: number
  readonly titleEn: string
  readonly titleEs: string
  readonly subtitleEn: string
  readonly subtitleEs: string
  readonly altEn: string
  readonly altEs: string
}

const DESKTOP_SIZE = { width: 3024, height: 1964 } as const
const IOS_SIZE = { width: 1206, height: 2622 } as const

function desktopAsset(
  name: string,
  copy: Omit<ScreenshotAsset, "id" | "srcDark" | "srcLight" | "width" | "height">,
): ScreenshotAsset {
  return {
    id: `desktop-${name}`,
    srcDark: `/screenshots/desktop-${name}-dark.webp`,
    srcLight: `/screenshots/desktop-${name}-light.webp`,
    ...DESKTOP_SIZE,
    ...copy,
  }
}

function iosAsset(
  name: string,
  copy: Omit<ScreenshotAsset, "id" | "srcDark" | "srcLight" | "width" | "height">,
): ScreenshotAsset {
  return {
    id: `ios-${name}`,
    srcDark: `/screenshots/ios-${name}-dark.webp`,
    srcLight: `/screenshots/ios-${name}-light.webp`,
    ...IOS_SIZE,
    ...copy,
  }
}

export const DESKTOP_SCREENSHOTS = {
  workspace: desktopAsset("workspace", {
    titleEn: "Chief & deployed agents",
    titleEs: "Chief y agentes desplegados",
    subtitleEn: "Chief · Isolated git worktrees · Multi-provider",
    subtitleEs: "Chief · Worktrees aislados · Multiproveedor",
    altEn: "Mango Harness desktop showing Chief chat, deployed agent steps, and live Bots sidebar",
    altEs: "Mango Harness escritorio mostrando el chat de Chief, pasos del agente y barra de Bots",
  }),
  bots: desktopAsset("bots", {
    titleEn: "Persistent bots & bot groups",
    titleEs: "Bots persistentes y grupos",
    subtitleEn: "Supervisors · @mentions · Shared memory",
    subtitleEs: "Supervisores · @menciones · Memoria compartida",
    altEn: "Mango Harness desktop showing a multi-bot group chat with supervisor and @mentions",
    altEs: "Mango Harness escritorio mostrando un grupo de bots con supervisor y @menciones",
  }),
  schedules: desktopAsset("schedules", {
    titleEn: "Recurring tasks",
    titleEs: "Tareas recurrentes",
    subtitleEn: "Interval · Daily · Weekly · Monthly",
    subtitleEs: "Intervalo · Diario · Semanal · Mensual",
    altEn: "Mango Harness recurring tasks schedule across bots and bot groups",
    altEs: "Calendario de tareas recurrentes de Mango Harness para bots y grupos",
  }),
  journeys: desktopAsset("journeys", {
    titleEn: "UI journeys canvas",
    titleEs: "Lienzo de journeys UI",
    subtitleEn: "Light & Dark captures · Pinned comment threads",
    subtitleEs: "Capturas Claro y Oscuro · Comentarios fijados",
    altEn: "Mango Harness UI Journeys review canvas with Light and Dark frames and pinned comments",
    altEs: "Lienzo de revisión de Journeys UI con capturas y comentarios fijados",
  }),
  browser: desktopAsset("browser", {
    titleEn: "Live agent browser",
    titleEs: "Navegador en vivo",
    subtitleEn: "Native H.264 stream · Take control anytime",
    subtitleEs: "Streaming H.264 nativo · Toma el control",
    altEn: "Mango Harness live browser stream with Take control toolbar",
    altEs: "Vista en vivo del navegador de un agente con botón Tomar control",
  }),
  providers: desktopAsset("providers", {
    titleEn: "Providers & usage windows",
    titleEs: "Proveedores y ventanas de uso",
    subtitleEn: "Claude Code · Codex · Antigravity · OpenCode · ZCode",
    subtitleEs: "Claude Code · Codex · Antigravity · OpenCode · ZCode",
    altEn: "Mango Harness Providers panel showing availability and live usage bars",
    altEs: "Panel de Proveedores mostrando disponibilidad y barras de uso en vivo",
  }),
  learning: desktopAsset("learning", {
    titleEn: "Self-learning Memories & Wiki",
    titleEs: "Memorias y Wiki autoaprendidos",
    subtitleEn: "Read-only background review per #project",
    subtitleEs: "Revisión en segundo plano solo lectura por #proyecto",
    altEn: "Mango Harness Memories and Wiki popover showing distilled lessons per project",
    altEs: "Popover de Memorias y Wiki con lecciones destiladas por proyecto",
  }),
} as const

export const IOS_SCREENS = {
  agents: iosAsset("agents", {
    titleEn: "Deployed agents",
    titleEs: "Agentes desplegados",
    subtitleEn: "Live progress on iPhone",
    subtitleEs: "Progreso en vivo en iPhone",
    altEn: "Mango Harness iPhone companion showing active deployed agents",
    altEs: "App de iPhone Mango Harness mostrando agentes desplegados activos",
  }),
  bots: iosAsset("bots", {
    titleEn: "Bots & schedules",
    titleEs: "Bots y horarios",
    subtitleEn: "Pinned groups · Next run timers",
    subtitleEs: "Grupos fijados · Próxima ejecución",
    altEn: "Mango Harness iPhone Bots list with upcoming scheduled runs",
    altEs: "Lista de Bots en iPhone con próximas ejecuciones programadas",
  }),
  groupChat: iosAsset("group-chat", {
    titleEn: "Bot group chat",
    titleEs: "Chat grupal de bots",
    subtitleEn: "Supervisor · @mentions · Real-time sync",
    subtitleEs: "Supervisor · @menciones · Sync en tiempo real",
    altEn: "Mango Harness iPhone multi-bot group chat synced over Tailscale",
    altEs: "Chat grupal de bots en iPhone sincronizado por Tailscale",
  }),
  providers: iosAsset("providers", {
    titleEn: "Providers on mobile",
    titleEs: "Proveedores en móvil",
    subtitleEn: "Live usage bars & resets",
    subtitleEs: "Barras de uso y reinicios",
    altEn: "Mango Harness iPhone Providers view with usage windows",
    altEs: "Vista de Proveedores en iPhone con ventanas de uso",
  }),
} as const
