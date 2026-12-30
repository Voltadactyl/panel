import type { Metadata } from "next"
import { connection } from "next/server"
import { Suspense } from "react"

import { brandName, logoUrl } from "@/lib/brand"
import { getSession } from "@/lib/session"

import "./globals.css"

export async function generateMetadata(): Promise<Metadata> {
  const session = await getSession()
  const brand = session.ok ? session.data.brand : undefined
  const name = brandName(brand)
  return {
    title: { default: name, template: `%s | ${name}` },
    description: "A self-hosted panel for deploying your apps.",
    icons: logoUrl(brand),
  }
}

export default function RootLayout({ children }: LayoutProps<"/">) {
  return (
    <html lang="en" className="antialiased">
      <body className="min-h-dvh">
        {children}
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
