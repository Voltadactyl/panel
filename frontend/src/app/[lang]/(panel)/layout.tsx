import { Suspense } from "react"

import { SiteHeader } from "@/components/site-header"
import { getSession } from "@/lib/session"

export default function PanelLayout({
  children,
  tabs,
}: {
  children: React.ReactNode
  tabs: React.ReactNode
}) {
  return (
    <>
      <Suspense fallback={<SiteHeader />}>
        <Header />
      </Suspense>
      {tabs}
      <main className="mx-auto max-w-5xl px-5 py-10 sm:px-8 sm:py-14">
        {children}
      </main>
    </>
  )
}

async function Header() {
  const session = await getSession()
  const user = session.ok ? (session.data.user ?? undefined) : undefined
  return (
    <SiteHeader
      brand={session.ok ? session.data.brand : { name: "", logo: null }}
      // Only what the browser needs.
      user={
        user && {
          id: user.id,
          picture: user.picture,
          username: user.username,
          first_name: user.first_name,
          last_name: user.last_name,
          is_admin: user.is_admin,
        }
      }
    />
  )
}
