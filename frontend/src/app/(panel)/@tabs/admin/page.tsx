import { Suspense } from "react"

import { AdminTabs, TabsPlaceholder } from "@/components/page-tabs"
import { getSession } from "@/lib/session"

export default function Page() {
  return (
    <Suspense fallback={<TabsPlaceholder />}>
      <Tabs />
    </Suspense>
  )
}

async function Tabs() {
  const session = await getSession()
  return session.ok && session.data.user?.is_admin ? <AdminTabs /> : null
}
