"use client"

import { TolgeeProvider } from "@tolgee/react"
import { useState } from "react"

import type { Language } from "@/lib/i18n"
import { createTolgee } from "@/lib/tolgee"

/** Gives the texts of one language to the parts of the page that run in the browser. */
export function Translations({
  language,
  messages,
  children,
}: {
  language: Language
  messages: Record<string, string>
  children: React.ReactNode
}) {
  const [data] = useState(() => ({ [`${language}:panel`]: messages }))
  const [tolgee] = useState(() =>
    createTolgee().init({ language, staticData: data })
  )
  return (
    <TolgeeProvider tolgee={tolgee} ssr={{ language, staticData: data }}>
      {children}
    </TolgeeProvider>
  )
}
