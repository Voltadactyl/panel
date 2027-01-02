import { FormatIcu } from "@tolgee/format-icu"
import { DevTools, Tolgee } from "@tolgee/web"

import type { Language } from "@/lib/i18n"

/** The texts of the panel. The ones of the backend are only needed on the server. */
const FILES: Record<Language, () => Promise<{ default: object }>> = {
  en: () => import("@/messages/panel/en.json"),
  nl: () => import("@/messages/panel/nl.json"),
  de: () => import("@/messages/panel/de.json"),
  fr: () => import("@/messages/panel/fr.json"),
  es: () => import("@/messages/panel/es.json"),
}

/** Loads a language. What isn't translated yet stays English. */
export async function loadMessages(
  language: Language
): Promise<Record<string, string>> {
  const [english, own] = await Promise.all([FILES.en(), FILES[language]()])
  const translated = Object.entries(own.default).filter(([, text]) => text)
  return { ...english.default, ...Object.fromEntries(translated) }
}

/** With a key, which is only for developing, texts can be changed in the page itself. */
export function createTolgee() {
  const apiKey = process.env.NEXT_PUBLIC_TOLGEE_API_KEY
  const tolgee = Tolgee().use(FormatIcu())
  return (apiKey ? tolgee.use(DevTools()) : tolgee).updateDefaults({
    apiKey,
    apiUrl: process.env.NEXT_PUBLIC_TOLGEE_API_URL,
    defaultNs: "panel",
  })
}
