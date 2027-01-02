import { getTranslate } from "@/lib/tolgee-server"
import { PlayIcon, RefreshIcon, StopIcon } from "@hugeicons/core-free-icons"
import { Suspense } from "react"

import { restartService, startService, stopService } from "@/app/actions"
import { ActionButton } from "@/components/action-button"
import { AutoRefresh } from "@/components/auto-refresh"
import { LoadError } from "@/components/load-error"
import { ServiceStatus } from "@/components/service-status"
import { getService, may, type ServiceProps } from "@/lib/service"

export default async function ServiceLayout({
  children,
  params,
}: ServiceProps & { children: React.ReactNode }) {
  const t = await getTranslate()

  return (
    <>
      <Suspense
        fallback={
          <p className="text-muted-foreground">{t("Loading service…")}</p>
        }
      >
        <Summary params={params} />
      </Suspense>
      <div className="grid grid-cols-1 gap-12">{children}</div>
    </>
  )
}

/** What a service is and how it's doing, above every tab. */
async function Summary({ params }: ServiceProps) {
  const t = await getTranslate()

  const result = await getService(params)
  if (!result.ok) return <LoadError message={result.error} />
  const service = result.data
  const { id, name, status } = service
  const canPower = may(service, "power")

  return (
    <>
      <AutoRefresh seconds={3} />
      <div className="mb-10 flex flex-wrap items-start justify-between gap-x-8 gap-y-5">
        <div className="min-w-0">
          <h1 className="wordmark text-4xl break-words">{name}</h1>
          <p className="mt-3 flex flex-wrap gap-x-5 gap-y-1">
            <ServiceStatus status={status} />
            <span className="break-all text-muted-foreground">
              {service.image}
            </span>
            {service.node && (
              <span className="text-muted-foreground">
                {t("on {node}", { node: service.node })}
              </span>
            )}
          </p>
          {service.join && (
            <p className="mt-2 font-medium break-all">
              <span className="font-normal text-muted-foreground">
                {t("Join at")}
              </span>{" "}
              {service.join}
            </p>
          )}
          {service.domain && (
            <a
              href={`https://${service.domain}`}
              target="_blank"
              rel="noreferrer"
              className="mt-2 inline-block font-medium break-all underline underline-offset-4"
            >
              {service.domain}
            </a>
          )}
        </div>
        <div className="flex flex-wrap items-center gap-2">
          {canPower && (status === "stopped" || status === "failed") && (
            <ActionButton
              action={startService.bind(null, id)}
              label={t("Start")}
              icon={PlayIcon}
            />
          )}
          {canPower && (status === "running" || status === "crashing") && (
            <>
              <ActionButton
                action={restartService.bind(null, id)}
                label={t("Restart")}
                icon={RefreshIcon}
              />
              <ActionButton
                action={stopService.bind(null, id)}
                label={t("Stop")}
                icon={StopIcon}
              />
            </>
          )}
        </div>
      </div>

      {service.error && (
        <p
          role="alert"
          className="mb-10 border-l-4 border-destructive bg-muted p-4 break-words"
        >
          {service.error}
        </p>
      )}

      {status === "unknown" && (
        <p className="mb-10 border-l-4 border-destructive bg-muted p-4">
          {service.node
            ? t(
                "The panel can't reach the node {node}, so it doesn't know if this service is running.",
                { node: service.node }
              )
            : t(
                "The panel can't reach Docker on this server, so it doesn't know if this service is running."
              )}
        </p>
      )}
    </>
  )
}
