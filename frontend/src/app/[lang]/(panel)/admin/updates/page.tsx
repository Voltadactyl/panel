import { getTranslate, T, title } from "@/lib/tolgee-server"
import { Suspense } from "react"

import { checkForUpdate, updatePanel } from "@/app/actions"
import { ActionButton } from "@/components/action-button"
import { LoadError } from "@/components/load-error"
import { UpdateProgress } from "@/components/update-progress"
import type { PanelUpdate } from "@/lib/api"
import { authedApi } from "@/lib/session"

export const generateMetadata = title("Updates")

export default async function UpdatesPage() {
  const t = await getTranslate()

  return (
    <>
      <h1 className="wordmark mb-8 text-4xl">{t("Updates")}</h1>
      <Suspense
        fallback={
          <p className="text-muted-foreground">{t("Loading version…")}</p>
        }
      >
        <Updates />
      </Suspense>
    </>
  )
}

async function Updates() {
  const t = await getTranslate()

  const result = await authedApi<PanelUpdate>("/update")
  if (!result.ok) return <LoadError message={result.error} />
  const { version, new: newer, is_updating, error, problem } = result.data
  if (is_updating) return <UpdateProgress to={newer?.version ?? ""} />

  return (
    <>
      <p className="mb-6 text-lg">
        <T
          keyName={"This panel runs version <b>{version}</b>."}
          params={{ version, b: <strong /> }}
        />
      </p>
      {error && (
        <p role="alert" className="mb-6 max-w-xl break-words text-destructive">
          {error}
        </p>
      )}
      {newer && (
        <section className="mb-8 max-w-xl border-t pt-6">
          <h2 className="text-xl font-bold">
            {t("Version {version} is available", { version: newer.version })}
          </h2>
          {newer.notes && (
            <p className="mt-3 max-h-80 overflow-y-auto break-words whitespace-pre-line">
              {newer.notes}
            </p>
          )}
          <p className="mt-3 mb-5">
            <a
              href={newer.url}
              className="font-medium underline underline-offset-4"
            >
              {t("See it on GitHub")}
            </a>
          </p>
          {problem ? (
            <p className="text-muted-foreground">{problem}</p>
          ) : (
            <>
              <p className="mb-4 text-muted-foreground">
                {t(
                  "The panel is away for about a minute, and your services keep running. If the new version doesn't start, this one comes back with its data."
                )}
              </p>
              <ActionButton
                action={updatePanel}
                label={t("Update to {version}", { version: newer.version })}
              />
            </>
          )}
        </section>
      )}
      <ActionButton
        action={checkForUpdate}
        label={t("Check for updates")}
        savedMessage={newer ? undefined : t("This is the newest version")}
      />
    </>
  )
}
