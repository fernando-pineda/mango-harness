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

const DESKTOP_SIZE = { width: 2880, height: 1800 } as const
const IOS_SIZE = { width: 1206, height: 2622 } as const

function desktopAsset(
  name: string,
  copy: Omit<ScreenshotAsset, "id" | "srcDark" | "srcLight" | "width" | "height">,
): ScreenshotAsset {
  return {
    id: `bots-${name}`,
    srcDark: `/screenshots/bots-${name}-dark.webp`,
    srcLight: `/screenshots/bots-${name}-light.webp`,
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
  home: desktopAsset("home", {
    titleEn: "Bots workspace & sidebar",
    titleEs: "Espacio de Bots y barra lateral",
    subtitleEn: "Pinned top-3 · Nested groups · Auto-sorted by activity · Sidebar footer controls",
    subtitleEs: "Top 3 fijados · Grupos anidados · Orden por actividad · Controles en el pie",
    altEn: "Mango Harness v0.1.3 Bots-only desktop showing the Bots sidebar with pinned top-3 grid, nested Growth and Product bot groups, status dots, sidebar footer controls, and Sol chat",
    altEs: "Mango Harness v0.1.3 escritorio solo de Bots mostrando barra lateral con top 3 fijados, grupos Growth y Product anidados, puntos de estado y chat de Sol",
  }),
  group: desktopAsset("group", {
    titleEn: "Nested bot groups & @mentions",
    titleEs: "Grupos anidados y @menciones",
    subtitleEn: "Supervisor coordination · Collapsible right sidebar · Live member replies",
    subtitleEs: "Coordinación con supervisor · Barra derecha plegable · Respuestas en vivo",
    altEn: "Mango Harness desktop Growth bot group chat with Sol supervising, @Vera and @Mateo mentions, and collapsible right sidebar with group options and members",
    altEs: "Chat grupal de bots Growth en Mango Harness con Sol supervisando, menciones a @Vera y @Mateo y barra derecha plegable",
  }),
  drawer: desktopAsset("drawer", {
    titleEn: "Floating deployed-agent drawer",
    titleEs: "Cajón flotante de agentes desplegados",
    subtitleEn: "24px floating card · Grouped tool calls · Collapsible thinking · On-demand only",
    subtitleEs: "Tarjeta flotante 24px · Herramientas agrupadas · Pensamiento plegable",
    altEn: "Mango Harness desktop showing a 24px rounded floating deployed-agent drawer with collapsible thinking and grouped tool calls delegated by a bot",
    altEs: "Mango Harness escritorio mostrando el cajón flotante redondeado de un agente desplegado con pensamiento plegable y llamadas agrupadas",
  }),
  schedules: desktopAsset("schedules", {
    titleEn: "Scheduled tasks & per-bot watchers",
    titleEs: "Tareas programadas y watchers por bot",
    subtitleEn: "Interval · Daily · Weekly · Monthly · Scoped to each bot or group",
    subtitleEs: "Intervalo · Diario · Semanal · Mensual · Propios de cada bot o grupo",
    altEn: "Mango Harness recurring tasks schedule scoped to a bot group with next run timers and toggles",
    altEs: "Tareas recurrentes de Mango Harness para un grupo de bots con horarios e interruptores",
  }),
  journeys: desktopAsset("journeys", {
    titleEn: "UI journeys review",
    titleEs: "Revisión de journeys UI",
    subtitleEn: "Light & Dark captures · Pinned comments · Opened from sidebar footer",
    subtitleEs: "Capturas Claro y Oscuro · Comentarios fijados · Acceso desde la barra lateral",
    altEn: "Mango Harness Journeys overview showing real desktop and mobile screen review flows published by bots",
    altEs: "Vista de Journeys de Mango Harness mostrando flujos de pantallas publicados por bots",
  }),
} as const

export const IOS_SCREENS = {
  home: iosAsset("bots-home", {
    titleEn: "iPhone Bots home",
    titleEs: "Inicio de Bots en iPhone",
    subtitleEn: "Top-3 pinned · Nested groups · Sleeping & working avatars",
    subtitleEs: "Top 3 fijados · Grupos anidados · Avatares activos y dormidos",
    altEn: "Mango Harness iOS BotsHomeView showing pinned top-3 bots, expanded Growth Squad nested group, and sleeping Fold avatars with status dots",
    altEs: "App iOS Mango Harness mostrando BotsHomeView con top 3 fijados, grupo Growth Squad expandido y avatares Fold con puntos de estado",
  }),
  dm: iosAsset("bot-dm", {
    titleEn: "Bot DM on iPhone",
    titleEs: "Chat con bot en iPhone",
    subtitleEn: "Real-time Tailscale sync · Push notifications",
    subtitleEs: "Sync en tiempo real por Tailscale · Notificaciones push",
    altEn: "Mango Harness iOS direct chat with a persistent bot synced over Tailscale",
    altEs: "Chat directo con un bot persistente en la app de iPhone sincronizado por Tailscale",
  }),
  create: iosAsset("bot-create", {
    titleEn: "Bot identity & Fold avatar",
    titleEs: "Identidad del bot y avatar Fold",
    subtitleEn: "9 shapes · 16 expressions · Unified provider picker",
    subtitleEs: "9 formas · 16 expresiones · Selector unificado de proveedor",
    altEn: "Mango Harness iOS Create Bot screen with animated Fold avatar picker and unified provider selector",
    altEs: "Pantalla Crear Bot en iOS con selector animado de avatar Fold y proveedor unificado",
  }),
} as const
