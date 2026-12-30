import type { Metadata } from "next"
import Link from "next/link"
import { Suspense } from "react"

import { LoadError } from "@/components/load-error"
import { NoAccess } from "@/components/no-access"
import { UsageCharts } from "@/components/usage-charts"
import type { UsageHistory } from "@/lib/api"
import { getService, may, type ServiceProps } from "@/lib/service"
import { authedApi } from "@/lib/session"
import { cn } from "@/lib/utils"

export const metadata: Metadata = { title: "Usage" }

type Props = ServiceProps & {
  searchParams: Promise<{ range?: string | string[] }>
}

const RANGES = [
  { id: "hour", label: "Last hour" },
  { id: "day", label: "24 hours" },
  { id: "week", label: "7 days" },
  { id: "month", label: "30 days" },
]

export default function Page(props: Props) {
  return (
    <Suspense fallback={<p className="text-muted-foreground">Loading…</p>}>
      <ServiceUsage {...props} />
    </Suspense>
  )
}

async function ServiceUsage({ params, searchParams }: Props) {
  const result = await getService(params)
  if (!result.ok) return null
  const service = result.data
  if (!may(service, "console")) return <NoAccess />
  const asked = (await searchParams).range
  const range = RANGES.find(({ id }) => id === asked)?.id ?? "hour"
  const usage = await authedApi<UsageHistory>(
    `/services/${service.id}/usage?range=${range}`
  )

  return (
    <section>
      <div className="mb-8 flex flex-wrap items-center justify-between gap-x-6 gap-y-3">
        <h2 className="text-xl font-bold">Usage</h2>
        <nav aria-label="Time" className="flex flex-wrap gap-1">
          {RANGES.map(({ id, label }) => (
            <Link
              key={id}
              href={`/services/${service.id}/usage?range=${id}`}
              scroll={false}
              aria-current={id === range ? "true" : undefined}
              className={cn(
                "rounded-md px-3 py-1.5 text-sm font-medium outline-none focus-visible:ring-3 focus-visible:ring-ring/50",
                id === range
                  ? "bg-foreground text-background"
                  : "text-muted-foreground hover:bg-muted"
              )}
            >
              {label}
            </Link>
          ))}
        </nav>
      </div>
      {!usage.ok ? (
        <LoadError message={usage.error} />
      ) : usage.data.points.length === 0 ? (
        <p className="bg-muted px-6 py-10 text-muted-foreground">
          Nothing was measured in this time. The panel measures a service every
          minute while it runs.
        </p>
      ) : (
        <>
          <UsageCharts
            key={range}
            usage={usage.data}
            memoryLimit={service.memory_mb}
            cpuLimit={service.cpus}
          />
          <p className="mt-6 text-sm text-muted-foreground">
            100% is one whole processor core.
            {range !== "hour" &&
              " Each point is an average, except for players, which is the most at once."}
          </p>
        </>
      )}
    </section>
  )
}
