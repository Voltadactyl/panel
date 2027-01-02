import { getTranslate, title } from "@/lib/tolgee-server"
import { Suspense } from "react"

import { LoadError } from "@/components/load-error"
import { Members } from "@/components/members"
import type { Member } from "@/lib/api"
import { NoAccess } from "@/components/no-access"
import { getService, may, type ServiceProps } from "@/lib/service"
import { authedApi } from "@/lib/session"

export const generateMetadata = title("Users")

export default async function Page({ params }: ServiceProps) {
  const t = await getTranslate()

  return (
    <Suspense
      fallback={<p className="text-muted-foreground">{t("Loading…")}</p>}
    >
      <ServiceUsers params={params} />
    </Suspense>
  )
}

async function ServiceUsers({ params }: ServiceProps) {
  const result = await getService(params)
  if (!result.ok) return null
  const service = result.data
  if (!may(service, "admin")) return <NoAccess />
  const members = await authedApi<Member[]>(`/services/${service.id}/members`)
  if (!members.ok) return <LoadError message={members.error} />
  return <Members id={service.id} members={members.data} />
}
