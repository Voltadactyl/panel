import { getTranslate, title } from "@/lib/tolgee-server"
import { Suspense } from "react"

import { ActivityList } from "@/components/activity-list"
import { NoAccess } from "@/components/no-access"
import { getService, may, type ServiceProps } from "@/lib/service"

export const generateMetadata = title("Activity")

type Props = ServiceProps & { searchParams: Promise<{ before?: string }> }

export default async function Page({ params, searchParams }: Props) {
  const t = await getTranslate()

  return (
    <Suspense
      fallback={<p className="text-muted-foreground">{t("Loading…")}</p>}
    >
      <ServiceActivity params={params} searchParams={searchParams} />
    </Suspense>
  )
}

async function ServiceActivity({ params, searchParams }: Props) {
  const t = await getTranslate()

  const result = await getService(params)
  if (!result.ok) return null
  const service = result.data
  if (!may(service, "activity")) return <NoAccess />
  return (
    <section>
      <h2 className="mb-4 text-xl font-bold">{t("Activity")}</h2>
      <ActivityList
        source={`/services/${service.id}/activity`}
        page={`/services/${service.id}/activity`}
        searchParams={searchParams}
      />
    </section>
  )
}
