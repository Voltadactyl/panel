import { Suspense } from "react"

import { ServiceTabs, TabsPlaceholder } from "@/components/page-tabs"
import { getService, type ServiceProps } from "@/lib/service"

export default function Page({ params }: ServiceProps) {
  return (
    <Suspense fallback={<TabsPlaceholder />}>
      <Tabs params={params} />
    </Suspense>
  )
}

async function Tabs({ params }: ServiceProps) {
  const result = await getService(params)
  if (!result.ok) return null
  return <ServiceTabs service={result.data} />
}
