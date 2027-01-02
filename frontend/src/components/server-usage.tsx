import { getTranslate } from "@/lib/tolgee-server"
import { LoadError } from "@/components/load-error"
import { Progress } from "@/components/ui/progress"
import { type Server, type Usage } from "@/lib/api"
import { formatBytes, formatUptime } from "@/lib/format"
import { authedApi } from "@/lib/session"

/** How busy the panel's own server is. */
export async function ServerUsage() {
  const t = await getTranslate()

  const result = await authedApi<Server>("/server")
  if (!result.ok) return <LoadError message={result.error} />

  const server = result.data
  const facts = [
    [t("Hostname"), server.hostname],
    [t("System"), server.os],
    [t("Kernel"), server.kernel],
    [
      t("Uptime"),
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
        <UsageMeter label={t("Memory")} usage={server.memory} />
        {server.disk && <UsageMeter label={t("Disk")} usage={server.disk} />}
      </div>
      <dl className="mt-12 grid gap-x-10 gap-y-6 bg-muted px-6 py-7 sm:grid-cols-2 sm:px-8">
        {facts.map(([label, value]) => (
          <div key={label}>
            <dt className="text-sm text-muted-foreground">{label}</dt>
            <dd className="mt-0.5 font-semibold break-words">
              {value ?? t("Unknown")}
            </dd>
          </div>
        ))}
      </dl>
    </>
  )
}

async function UsageMeter({ label, usage }: { label: string; usage: Usage }) {
  const t = await getTranslate()

  return (
    <Meter
      label={label}
      percent={usage.total > 0 ? (usage.used / usage.total) * 100 : 0}
      detail={t("{used} of {total}", {
        used: formatBytes(usage.used),
        total: formatBytes(usage.total),
      })}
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
        <h3 className="text-lg font-bold">{label}</h3>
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
