import type { Metadata } from "next"

import { APP_ICON_URL } from "@/lib/brand"

import "./globals.css"

export const metadata: Metadata = {
  title: { default: "Voltadactyl", template: "%s | Voltadactyl" },
  description: "A self-hosted panel for deploying your apps.",
  icons: APP_ICON_URL,
}

export default function RootLayout({ children }: LayoutProps<"/">) {
  return (
    <html lang="en" className="antialiased">
      <body className="min-h-dvh">{children}</body>
    </html>
  )
}
