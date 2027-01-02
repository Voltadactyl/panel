"use client"

import { useTolgee } from "@tolgee/react"
import { usePathname } from "next/navigation"

import { withoutLanguage } from "@/lib/i18n"

/** The language of the page, for dates and numbers. */
export function useLanguage(): string {
  return useTolgee(["language"]).getLanguage() ?? "en"
}

/** The path as it's in the address bar, also while Next.js makes the page on the server. */
export function useShownPath(): string {
  return withoutLanguage(usePathname())
}
