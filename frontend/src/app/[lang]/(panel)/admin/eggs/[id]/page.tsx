import Link from "next/link"
import { notFound } from "next/navigation"
import { Suspense } from "react"

import { removeEgg, setEggGroup, updateEgg } from "@/app/actions"
import { EggDialog } from "@/components/egg-form"
import { GroupDialog } from "@/components/egg-group"
import { LoadError } from "@/components/load-error"
import { LocalTime } from "@/components/local-time"
import { RemoveButton } from "@/components/remove-button"
import { buttonVariants } from "@/components/ui/button"
import type { Egg, EggDetails } from "@/lib/api"
import { byGroup } from "@/lib/groups"
import { authedApi } from "@/lib/session"
import { getTranslate, T, title } from "@/lib/tolgee-server"
import { cn } from "@/lib/utils"

export const generateMetadata = title("Egg")

type Props = { params: Promise<{ id: string }> }

export default async function EggPage({ params }: Props) {
  const t = await getTranslate()

  return (
    <>
      <Link
        href="/admin/eggs"
        className="text-sm font-medium underline underline-offset-4"
      >
        {t("Back to eggs")}
      </Link>
      <Suspense
        fallback={
          <p className="mt-4 text-muted-foreground">{t("Loading egg…")}</p>
        }
      >
        <Content params={params} />
      </Suspense>
    </>
  )
}

async function Content({ params }: Props) {
  const t = await getTranslate()

  const id = Number((await params).id)
  const [result, eggs] = await Promise.all([
    authedApi<EggDetails>(`/eggs/${id}`),
    authedApi<Egg[]>("/eggs"),
  ])
  if (!result.ok) {
    if (result.status === 404) notFound()
    return <LoadError message={result.error} />
  }
  const egg = result.data
  const groups = byGroup(eggs.ok ? eggs.data : [])

  return (
    <>
      <h1 className="wordmark mt-4 text-4xl break-words">{egg.name}</h1>
      {egg.description && (
        <p className="mt-3 max-w-2xl break-words text-muted-foreground">
          {egg.description}
        </p>
      )}
      <div className="mt-6 mb-10 flex flex-wrap gap-2">
        <Link
          href={`/admin/services/new/egg-${id}`}
          className={buttonVariants({ size: "lg", className: "px-4" })}
        >
          {t("Add game server")}
        </Link>
        <EggDialog
          action={updateEgg.bind(null, id)}
          url={egg.url ?? undefined}
          isUpdate
        />
        {egg.has_file && (
          <a
            href={`/eggs/${id}`}
            download
            className={cn(
              buttonVariants({ variant: "outline", size: "lg" }),
              "px-4"
            )}
          >
            {t("Export")}
          </a>
        )}
        <RemoveButton
          name={egg.name}
          action={removeEgg.bind(null, id)}
          label={t("Remove egg")}
          description={t(
            "You can't add new servers from it anymore. The ones you have keep working."
          )}
        />
      </div>

      {egg.unsupported.length > 0 && (
        <p className="mb-10 max-w-2xl bg-muted px-5 py-4 break-words">
          {t(
            "The panel can't set the port in {files} for you. If the game ignores its public port, change it there.",
            { files: egg.unsupported.join(", ") }
          )}
        </p>
      )}

      <Part title={t("About")}>
        <dl>
          <Row label={t("Created by")}>{egg.author || t("Unknown")}</Row>
          <Row label={t("Group")}>
            <span className="flex flex-wrap items-center gap-3">
              {egg.group ?? t("None")}
              <GroupDialog
                action={setEggGroup.bind(null, id)}
                group={egg.group}
                groups={groups.flatMap(([group]) => group ?? [])}
              />
            </span>
          </Row>
          {egg.imported_by && egg.imported_at && (
            <Row label={t("Imported by")}>
              {egg.imported_by}, <LocalTime at={egg.imported_at} />
            </Row>
          )}
          {egg.url && (
            <Row label={t("Source")}>
              <a
                href={egg.url}
                target="_blank"
                rel="noreferrer"
                className="underline underline-offset-4"
              >
                {egg.url}
              </a>
            </Row>
          )}
          <Row label={t("Servers")}>
            {egg.servers.length === 0
              ? t("None")
              : egg.servers.map(({ id, name }, index) => (
                  <span key={id}>
                    {index > 0 && ", "}
                    <Link
                      href={`/services/${id}`}
                      className="underline underline-offset-4"
                    >
                      {name}
                    </Link>
                  </span>
                ))}
          </Row>
        </dl>
      </Part>

      <Part title={t("Configuration")}>
        <dl>
          <Row label={t("Docker images")}>
            <ul>
              {egg.images.map(([label, image]) => (
                <li key={label}>
                  {image}
                  {label !== image && (
                    <span className="text-muted-foreground"> ({label})</span>
                  )}
                </li>
              ))}
            </ul>
          </Row>
          <Row label={t("Start command")}>
            <code className="font-mono text-sm">{egg.startup}</code>
          </Row>
          {egg.stop && (
            <Row label={t("Stop command")}>
              <code className="font-mono text-sm">{egg.stop}</code>
            </Row>
          )}
          {egg.done.length > 0 && (
            <Row label={t("Ready when it prints")}>
              <code className="font-mono text-sm">{egg.done.join(", ")}</code>
            </Row>
          )}
          {egg.files.length > 0 && (
            <Row label={t("Files it changes")}>{egg.files.join(", ")}</Row>
          )}
        </dl>
      </Part>

      <Part title={t("Variables")}>
        {egg.variables.length === 0 ? (
          <p className="border-t py-4 text-muted-foreground">{t("None")}</p>
        ) : (
          <ul className="border-t">
            {egg.variables.map((variable) => (
              <li
                key={variable.name}
                className="grid gap-x-10 gap-y-2 border-b py-4 md:grid-cols-[1.4fr_1fr]"
              >
                <div className="min-w-0 break-words">
                  <p className="font-semibold">{variable.label}</p>
                  {variable.description && (
                    <p className="mt-1 text-sm whitespace-pre-line text-muted-foreground">
                      {variable.description}
                    </p>
                  )}
                </div>
                <div className="min-w-0 text-sm break-all">
                  <code className="font-mono">{variable.name}</code>
                  <p className="mt-1 text-muted-foreground">
                    {variable.default ? (
                      <T
                        keyName={"Default: <b>{value}</b>"}
                        params={{
                          value: variable.default,
                          b: <span className="text-foreground" />,
                        }}
                      />
                    ) : (
                      t("No default")
                    )}
                  </p>
                  {variable.rules.some(Boolean) && (
                    <p className="text-muted-foreground">
                      {t("Rules: {rules}", {
                        rules: variable.rules.join(", "),
                      })}
                    </p>
                  )}
                </div>
              </li>
            ))}
          </ul>
        )}
      </Part>

      <Part title={t("Install script")}>
        {egg.install ? (
          <>
            <p className="mb-4 break-words text-muted-foreground">
              {t("Runs once in {image}, with {entrypoint}.", {
                image: egg.install.image,
                entrypoint: egg.install.entrypoint,
              })}
            </p>
            <pre
              tabIndex={0}
              role="region"
              aria-label={t("Install script")}
              className="max-h-[30rem] overflow-auto bg-ink p-4 font-mono text-sm leading-6 text-bone rounded-md"
            >
              {egg.install.script}
            </pre>
          </>
        ) : (
          <p className="border-t py-4 text-muted-foreground">{t("None")}</p>
        )}
      </Part>
    </>
  )
}

function Part({
  title,
  children,
}: {
  title: string
  children: React.ReactNode
}) {
  return (
    <section className="mb-12">
      <h2 className="mb-4 text-xl font-bold">{title}</h2>
      {children}
    </section>
  )
}

function Row({
  label,
  children,
}: {
  label: string
  children: React.ReactNode
}) {
  return (
    <div className="gap-6 border-t py-3 last:border-b sm:flex">
      <dt className="shrink-0 text-muted-foreground sm:w-48">{label}</dt>
      <dd className="min-w-0 break-words [overflow-wrap:anywhere]">
        {children}
      </dd>
    </div>
  )
}
