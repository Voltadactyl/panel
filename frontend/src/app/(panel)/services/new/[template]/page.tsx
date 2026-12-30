import type { Metadata } from "next"
import Link from "next/link"
import { notFound } from "next/navigation"
import { Suspense } from "react"

import { addService } from "@/app/actions"
import { AccessFields } from "@/components/access-fields"
import { ActionForm, Field } from "@/components/action-form"
import {
  EulaField,
  GameFields,
  LimitFields,
  SourceFields,
  VariablesField,
} from "@/components/settings-fields"
import { LoadError } from "@/components/load-error"
import type { Allocation, Node, Template } from "@/lib/api"
import { authedApi } from "@/lib/session"

export const metadata: Metadata = { title: "Add service" }

type Props = { params: Promise<{ template: string }> }

export default function NewServiceFormPage({ params }: Props) {
  return (
    <Suspense fallback={<p className="text-muted-foreground">Loading…</p>}>
      <Content params={params} />
    </Suspense>
  )
}

async function Content({ params }: Props) {
  const id = (await params).template
  const [templates, nodes, allocations] = await Promise.all([
    authedApi<Template[]>("/templates"),
    authedApi<Node[]>("/nodes"),
    authedApi<Allocation[]>("/allocations"),
  ])
  if (!templates.ok) return <LoadError message={templates.error} />
  if (!nodes.ok) return <LoadError message={nodes.error} />
  if (!allocations.ok) return <LoadError message={allocations.error} />
  const template = templates.data.find((template) => template.id === id)
  const isGitHub = id === "github"
  const isEgg = id.startsWith("egg-")
  if (!template && !isGitHub && id !== "custom") notFound()

  return (
    <div className="max-w-md">
      <Link
        href="/"
        className="text-sm font-medium underline underline-offset-4"
      >
        Back to services
      </Link>
      <h1 className="wordmark mt-4 mb-3 text-4xl">
        {isGitHub
          ? "Deploy from GitHub"
          : `Add ${template?.name ?? "a Docker image"}`}
      </h1>
      <p className="mb-8 text-muted-foreground">
        {template
          ? template.kind === "database"
            ? `Runs ${template.image}. The panel makes the passwords for you.`
            : isEgg
              ? "Installs the game with its egg and runs it. This can take a while, because some games are large."
              : `Runs ${template.image}.`
          : isGitHub
            ? "The panel builds the repository's Dockerfile and keeps it running."
            : "The panel downloads the image and keeps it running."}
      </p>
      <ActionForm
        action={addService.bind(null, id)}
        submitLabel="Add and start"
      >
        <Field
          label="Name"
          name="name"
          required
          maxLength={40}
          autoComplete="off"
          autoCapitalize="none"
          defaultValue={isEgg ? nameFor(template?.name) : template?.id}
          hint="Other services on the same node use this name to connect. Lowercase letters, numbers and hyphens."
        />
        {isGitHub && <SourceFields />}
        {!template && <CustomFields withImage={!isGitHub} />}
        <AccessFields
          withDomain={!template || template.kind === "app"}
          isGame={template?.kind === "game"}
          extraPorts={isEgg ? [] : undefined}
          nodes={nodes.data}
          allocations={allocations.data}
        />
        {template?.settings && <GameFields settings={template.settings} />}
        <LimitFields memory={template?.memory_mb} needsMemory={isEgg} />
        {template?.eula && <EulaField url={template.eula} />}
      </ActionForm>
    </div>
  )
}

/** A name for a service from an egg, whose own name can have any letters. */
function nameFor(egg = "") {
  const name = egg.toLowerCase().replace(/[^a-z0-9]+/g, "-")
  return name.slice(0, 40).replace(/^-|-$/g, "")
}

function CustomFields({ withImage }: { withImage: boolean }) {
  return (
    <>
      {withImage && (
        <Field
          label="Docker image"
          name="image"
          required
          maxLength={255}
          autoComplete="off"
          autoCapitalize="none"
          placeholder="nginx:latest"
        />
      )}
      <Field
        label="Port the app listens on"
        name="port"
        type="number"
        min={1}
        max={65535}
        required
        placeholder="80"
        className="w-32"
      />
      <VariablesField />
    </>
  )
}
