import { getTranslate, title } from "@/lib/tolgee-server"
import { Suspense } from "react"

import { NoAccess } from "@/components/no-access"
import { Players } from "@/components/players"
import { getService, may, type ServiceProps } from "@/lib/service"

export const generateMetadata = title("Players")

export default async function Page({ params }: ServiceProps) {
  const t = await getTranslate()

  return (
    <Suspense
      fallback={<p className="text-muted-foreground">{t("Loading…")}</p>}
    >
      <ServicePlayers params={params} />
    </Suspense>
  )
}

async function ServicePlayers({ params }: ServiceProps) {
  const t = await getTranslate()

  const result = await getService(params)
  if (!result.ok) return null
  const service = result.data
  if (!may(service, "console")) return <NoAccess />
  if (!service.has_players) {
    return (
      <p className="text-muted-foreground">
        {t("Only servers for Minecraft: Java Edition have this.")}
      </p>
    )
  }
  return <Players id={service.id} isRunning={service.status === "running"} />
}
