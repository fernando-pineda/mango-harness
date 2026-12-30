import { createContext, useCallback, useContext, useEffect, useMemo, useState, type ReactNode } from "react"

export type Lang = "en" | "es"

export interface LocalizedText {
  readonly en: string
  readonly es: string
}

interface LangContextValue {
  readonly lang: Lang
  readonly setLang: (lang: Lang) => void
  readonly toggleLang: () => void
  readonly t: (en: string, es: string) => string
  readonly pick: (text: LocalizedText) => string
}

const STORAGE_KEY = "mango-web-lang"

function detectInitialLang(): Lang {
  if (typeof window === "undefined") return "en"
  try {
    const stored = window.localStorage.getItem(STORAGE_KEY)
    if (stored === "en" || stored === "es") return stored
    const param = new URLSearchParams(window.location.search).get("lang")
    if (param === "en" || param === "es") return param
  } catch {
    // ignore storage errors
  }
  return "en"
}

const LangContext = createContext<LangContextValue | null>(null)

export function LangProvider({ children }: { readonly children: ReactNode }) {
  const [lang, setLangState] = useState<Lang>(detectInitialLang)

  useEffect(() => {
    document.documentElement.lang = lang
    try {
      window.localStorage.setItem(STORAGE_KEY, lang)
    } catch {
      // ignore
    }
  }, [lang])

  const setLang = useCallback((next: Lang) => {
    setLangState(next)
  }, [])

  const toggleLang = useCallback(() => {
    setLangState((prev) => (prev === "en" ? "es" : "en"))
  }, [])

  const t = useCallback((en: string, es: string) => (lang === "es" ? es : en), [lang])

  const pick = useCallback((text: LocalizedText) => (lang === "es" ? text.es : text.en), [lang])

  const value = useMemo(
    () => ({ lang, setLang, toggleLang, t, pick }),
    [lang, setLang, toggleLang, t, pick],
  )

  return <LangContext.Provider value={value}>{children}</LangContext.Provider>
}

export function useLang(): LangContextValue {
  const ctx = useContext(LangContext)
  if (!ctx) {
    throw new Error("useLang must be used inside LangProvider")
  }
  return ctx
}
