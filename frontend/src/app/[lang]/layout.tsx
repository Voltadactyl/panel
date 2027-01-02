import type { Metadata } from "next"
import { connection } from "next/server"
import { lang } from "next/root-params"
import { notFound } from "next/navigation"
import { Suspense } from "react"

import { Translations } from "@/components/translations"
import { isLanguage, LANGUAGES } from "@/lib/i18n"
import { loadMessages } from "@/lib/tolgee"
import { getTranslate } from "@/lib/tolgee-server"

import { brandName, logoUrl } from "@/lib/brand"
import { getSession } from "@/lib/session"

import "./globals.css"

export async function generateMetadata(): Promise<Metadata> {
  const t = await getTranslate()
  const session = await getSession()
  const brand = session.ok ? session.data.brand : undefined
  const name = brandName(brand)
  return {
    title: { default: name, template: `%s | ${name}` },
    description: t("A self-hosted panel for deploying your apps."),
    icons: logoUrl(brand),
  }
}

export const generateStaticParams = () =>
  Object.keys(LANGUAGES).map((lang) => ({ lang }))

export default async function RootLayout({ children }: LayoutProps<"/[lang]">) {
  const language = await lang()
  if (!isLanguage(language)) notFound()

  return (
    <html lang={language} className="antialiased">
      <body className="min-h-dvh">
        <Translations
          language={language}
          messages={await loadMessages(language)}
        >
          {children}
        </Translations>
        <Suspense>
          <OnRequest />
        </Suspense>
      </body>
    </html>
  )
}

/** Tells Next.js that even pages without data depend on the panel's name in their title. */
async function OnRequest() {
  await connection()
  return null
}
