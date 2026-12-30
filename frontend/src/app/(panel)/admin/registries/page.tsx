import type { Metadata } from "next"
import { Suspense } from "react"

import { addRegistry, removeRegistry } from "@/app/actions"
import { ActionForm, Field } from "@/components/action-form"
import { LoadError } from "@/components/load-error"
import { RemoveButton } from "@/components/remove-button"
import type { Registry } from "@/lib/api"
import { authedApi } from "@/lib/session"

export const metadata: Metadata = { title: "Registries" }

export default function RegistriesPage() {
  return (
    <>
      <h1 className="wordmark mb-3 text-4xl">Registries</h1>
      <p className="mb-8 max-w-xl text-muted-foreground">
        Log in to a registry to use its private Docker images, for services,
        Compose files and the images that builds start from.
      </p>
      <Suspense
        fallback={<p className="text-muted-foreground">Loading registries…</p>}
      >
        <Registries />
      </Suspense>
      <h2 className="mb-5 text-xl font-bold">Add or change a login</h2>
      <ActionForm
        action={addRegistry}
        submitLabel="Test and save"
        savedMessage="It works, and was saved"
        className="max-w-md"
      >
        <Field
          label="Registry"
          name="host"
          maxLength={300}
          inputMode="url"
          autoComplete="off"
          autoCapitalize="none"
          spellCheck={false}
          placeholder="ghcr.io"
          hint="The start of the image's name, such as ghcr.io. Leave it empty for Docker Hub."
        />
        <Field
          label="Username"
          name="username"
          required
          maxLength={200}
          autoComplete="off"
          autoCapitalize="none"
          spellCheck={false}
        />
        <Field
          label="Access token"
          name="token_password"
          type="password"
          required
          maxLength={10000}
          autoComplete="off"
          hint="It only has to read images. On GitHub, that's a classic token with read:packages."
        />
      </ActionForm>
    </>
  )
}

async function Registries() {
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
              Logs in as {username}
            </p>
          </div>
          <RemoveButton
            name={host}
            action={removeRegistry.bind(null, id)}
            label="Remove login"
            description="Services that run now keep running, but the panel can't download this registry's private images anymore."
          />
        </li>
      ))}
    </ul>
  )
}
