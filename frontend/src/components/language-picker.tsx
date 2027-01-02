"use client"

import { useTranslate } from "@tolgee/react"

import { LANGUAGE_COOKIE, LANGUAGES } from "@/lib/i18n"
import { useLanguage } from "@/lib/use-language"

/** Chooses the language of the panel in this browser. */
export function LanguagePicker() {
  const { t } = useTranslate()
  const language = useLanguage()

  return (
    <select
      aria-label={t("Language")}
      value={language}
      onChange={({ target }) => {
        const year = 60 * 60 * 24 * 365
        document.cookie = `${LANGUAGE_COOKIE}=${target.value}; path=/; max-age=${year}; samesite=lax`
        location.reload()
      }}
      className="h-10 w-full max-w-60 rounded-lg border border-input bg-white px-2.5 text-base outline-none focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/50 dark:bg-input/30"
    >
      {Object.entries(LANGUAGES).map(([id, name]) => (
        <option key={id} value={id} lang={id}>
          {name}
        </option>
      ))}
    </select>
  )
}
