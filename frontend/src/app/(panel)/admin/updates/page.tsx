import type { Metadata } from "next"
import { Suspense } from "react"

import { checkForUpdate, updatePanel } from "@/app/actions"
import { ActionButton } from "@/components/action-button"
import { LoadError } from "@/components/load-error"
import { UpdateProgress } from "@/components/update-progress"
import type { PanelUpdate } from "@/lib/api"
import { authedApi } from "@/lib/session"

export const metadata: Metadata = { title: "Updates" }

export default function UpdatesPage() {
  return (
    <>
      <h1 className="wordmark mb-8 text-4xl">Updates</h1>
      <Suspense
        fallback={<p className="text-muted-foreground">Loading version…</p>}
      >
        <Updates />
      </Suspense>
    </>
  )
}

async function Updates() {
  const result = await authedApi<PanelUpdate>("/update")
  if (!result.ok) return <LoadError message={result.error} />
  const { version, new: newer, is_updating, error, problem } = result.data
  if (is_updating) return <UpdateProgress to={newer?.version ?? ""} />

  return (
    <>
      <p className="mb-6 text-lg">
        This panel runs version <strong>{version}</strong>.
      </p>
      {error && (
        <p role="alert" className="mb-6 max-w-xl break-words text-destructive">
          {error}
        </p>
      )}
      {newer && (
        <section className="mb-8 max-w-xl border-t pt-6">
          <h2 className="text-xl font-bold">
            Version {newer.version} is available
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
              See it on GitHub
            </a>
          </p>
          {problem ? (
            <p className="text-muted-foreground">{problem}</p>
          ) : (
            <>
              <p className="mb-4 text-muted-foreground">
                The panel is away for about a minute, and your services keep
                running. If the new version doesn&apos;t start, this one comes
                back with its data.
              </p>
              <ActionButton
                action={updatePanel}
                label={`Update to ${newer.version}`}
              />
            </>
          )}
        </section>
      )}
      <ActionButton
        action={checkForUpdate}
        label="Check for updates"
        savedMessage={newer ? undefined : "This is the newest version"}
      />
    </>
  )
}
