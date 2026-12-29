import { Suspense } from "react"

import { SiteHeader } from "@/components/site-header"
import { getSession } from "@/lib/session"

export default function PanelLayout({
  children,
}: {
  children: React.ReactNode
}) {
  return (
    <>
      <Suspense fallback={<SiteHeader isAdmin={false} />}>
        <Header />
      </Suspense>
      <main className="mx-auto max-w-5xl px-5 py-10 sm:px-8 sm:py-14">
        {children}
      </main>
    </>
  )
}

async function Header() {
  const session = await getSession()
  return <SiteHeader isAdmin={session.ok && !!session.data.user?.is_admin} />
}
