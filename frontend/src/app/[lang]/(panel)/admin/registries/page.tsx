import { getTranslate, title } from "@/lib/tolgee-server"
import { Suspense } from "react"

import { addRegistry, removeRegistry } from "@/app/actions"
import { ActionForm, Field } from "@/components/action-form"
import { LoadError } from "@/components/load-error"
import { RemoveButton } from "@/components/remove-button"
import type { Registry } from "@/lib/api"
import { authedApi } from "@/lib/session"

export const generateMetadata = title("Registries")

export default async function RegistriesPage() {
  const t = await getTranslate()

  return (
    <>
      <h1 className="wordmark mb-3 text-4xl">{t("Registries")}</h1>
      <p className="mb-8 max-w-xl text-muted-foreground">
        {t(
          "Log in to a registry to use its private Docker images, for services, Compose files and the images that builds start from."
        )}
      </p>
      <Suspense
        fallback={
          <p className="text-muted-foreground">{t("Loading registries…")}</p>
        }
      >
        <Registries />
      </Suspense>
      <h2 className="mb-5 text-xl font-bold">{t("Add or change a login")}</h2>
      <ActionForm
        action={addRegistry}
        submitLabel={t("Test and save")}
        savedMessage={t("It works, and was saved")}
        className="max-w-md"
      >
        <Field
          label={t("Registry")}
          name="host"
          maxLength={300}
          inputMode="url"
          autoComplete="off"
          autoCapitalize="none"
          spellCheck={false}
          placeholder="ghcr.io"
          hint={t(
            "The start of the image's name, such as ghcr.io. Leave it empty for Docker Hub."
          )}
        />
        <Field
          label={t("Username")}
          name="username"
          required
          maxLength={200}
          autoComplete="off"
          autoCapitalize="none"
          spellCheck={false}
        />
        <Field
          label={t("Access token")}
          name="token_password"
          type="password"
          required
          maxLength={10000}
          autoComplete="off"
          hint={t(
            "It only has to read images. On GitHub, that's a classic token with read:packages."
          )}
        />
      </ActionForm>
    </>
  )
}

async function Registries() {
  const t = await getTranslate()

  const result = await authedApi<Registry[]>("/registries")
  if (!result.ok) return <LoadError message={result.error} />
  if (result.data.length === 0) return null

  return (
    <ul className="mb-12 border-t">
      {result.data.map(({ id, host, username }) => (
        <li
          key={id}
          className="flex items-center justify-between gap-4 border-b py-3"
        >
          <div className="min-w-0">
            <p className="font-semibold break-all">
              {host === "docker.io" ? "Docker Hub" : host}
            </p>
            <p className="text-sm break-all text-muted-foreground">
              {t("Logs in as {username}", { username })}
            </p>
          </div>
          <RemoveButton
            name={host}
            action={removeRegistry.bind(null, id)}
            label={t("Remove login")}
            description={t(
              "Services that run now keep running, but the panel can't download this registry's private images anymore."
            )}
          />
        </li>
      ))}
    </ul>
  )
}
