import { Suspense } from "react"

import { SettingsTabs, TabsPlaceholder } from "@/components/page-tabs"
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
  if (!session.ok || !session.data.user) return null
  return <SettingsTabs isAdmin={session.data.user.is_admin} />
}
