import { createServerInstance } from "@tolgee/react/server"
import type { Metadata } from "next"
import { lang } from "next/root-params"

import { isLanguage } from "@/lib/i18n"
import { createTolgee, loadMessages } from "@/lib/tolgee"

/** The language of the page that's being made. */
export async function pageLanguage() {
  const name = await lang()
  return isLanguage(name) ? name : "en"
}

export const { getTranslate, T } = createServerInstance({
  getLocale: pageLanguage,
  createTolgee: async (name) => {
    const language = isLanguage(name) ? name : "en"
    return createTolgee().init({
      language,
      observerOptions: { fullKeyEncode: true },
      staticData: { [`${language}:panel`]: await loadMessages(language) },
    })
  },
})

/** Makes the generateMetadata function of a page with this title. */
export function title(text: string) {
  return async (): Promise<Metadata> => {
    const t = await getTranslate()
    return { title: t(text) }
  }
}
