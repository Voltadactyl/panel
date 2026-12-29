import type { Metadata } from "next"
import { Suspense } from "react"

import { AutoRefresh } from "@/components/auto-refresh"
import { LoadError } from "@/components/load-error"
import { Progress } from "@/components/ui/progress"
import { type Server, type Usage } from "@/lib/api"
import { formatBytes, formatUptime } from "@/lib/format"
import { authedApi } from "@/lib/session"

export const metadata: Metadata = { title: "Server" }

export default function ServerPage() {
  return (
    <>
      <h1 className="wordmark mb-8 text-4xl">Server</h1>
      <Suspense
        fallback={<p className="text-muted-foreground">Loading server…</p>}
      >
        <ServerDetails />
      </Suspense>
      <AutoRefresh seconds={5} />
    </>
  )
}

async function ServerDetails() {
  const result = await authedApi<Server>("/server")
  if (!result.ok) return <LoadError message={result.error} />

  const server = result.data
  const facts = [
    ["Hostname", server.hostname],
    ["System", server.os],
    ["Kernel", server.kernel],
    [
      "Uptime",
      server.uptime_seconds === null
        ? null
        : formatUptime(server.uptime_seconds),
    ],
  ]

  return (
    <>
      <div className="grid gap-9">
        <Meter
          label="CPU"
          percent={server.cpu_percent}
          detail={`${server.cpu_count} ${server.cpu_count === 1 ? "core" : "cores"}`}
        />
        <UsageMeter label="Memory" usage={server.memory} />
        {server.disk && <UsageMeter label="Disk" usage={server.disk} />}
      </div>
      <dl className="mt-12 grid gap-x-10 gap-y-6 bg-muted px-6 py-7 sm:grid-cols-2 sm:px-8">
        {facts.map(([label, value]) => (
          <div key={label}>
            <dt className="text-sm text-muted-foreground">{label}</dt>
            <dd className="mt-0.5 font-semibold break-words">
              {value ?? "Unknown"}
            </dd>
          </div>
        ))}
      </dl>
    </>
  )
}

function UsageMeter({ label, usage }: { label: string; usage: Usage }) {
  return (
    <Meter
      label={label}
      percent={usage.total > 0 ? (usage.used / usage.total) * 100 : 0}
      detail={`${formatBytes(usage.used)} of ${formatBytes(usage.total)}`}
    />
  )
}

function Meter({
  label,
  percent,
  detail,
}: {
  label: string
  percent: number
  detail: string
}) {
  const value = Math.round(percent)
  return (
    <div>
      <div className="mb-2.5 flex items-baseline gap-3">
        <h2 className="text-lg font-bold">{label}</h2>
        <span className="text-muted-foreground tabular-nums">{detail}</span>
        <span className="ml-auto text-2xl font-bold tabular-nums">
          {value}%
        </span>
      </div>
      <Progress
        value={value}
        aria-label={`${label} use`}
        className="**:data-[slot=progress-track]:h-3 **:data-[slot=progress-track]:rounded-none"
      />
    </div>
  )
}
