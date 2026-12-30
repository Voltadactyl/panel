import type { Metadata } from "next"
import { Suspense } from "react"

import { NoAccess } from "@/components/no-access"
import { Players } from "@/components/players"
import { getService, may, type ServiceProps } from "@/lib/service"

export const metadata: Metadata = { title: "Players" }

export default function Page({ params }: ServiceProps) {
  return (
    <Suspense fallback={<p className="text-muted-foreground">Loading…</p>}>
      <ServicePlayers params={params} />
    </Suspense>
  )
}

async function ServicePlayers({ params }: ServiceProps) {
  const result = await getService(params)
  if (!result.ok) return null
  const service = result.data
  if (!may(service, "console")) return <NoAccess />
  if (!service.has_players) {
    return (
      <p className="text-muted-foreground">
        Only servers for Minecraft: Java Edition have this.
      </p>
    )
  }
  return <Players id={service.id} isRunning={service.status === "running"} />
}
