import type { Metadata } from "next"
import Link from "next/link"
import { notFound } from "next/navigation"
import { Suspense } from "react"

import { addService } from "@/app/actions"
import { ActionForm, Field, TextField } from "@/components/action-form"
import { LoadError } from "@/components/load-error"
import type { Template } from "@/lib/api"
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
  const templates = await authedApi<Template[]>("/templates")
  if (!templates.ok) return <LoadError message={templates.error} />
  const template = templates.data.find((template) => template.id === id)
  if (!template && id !== "custom") notFound()

  return (
    <div className="max-w-md">
      <Link
        href="/services/new"
        className="text-sm font-medium underline underline-offset-4"
      >
        All templates
      </Link>
      <h1 className="wordmark mt-4 mb-3 text-4xl">
        Add {template?.name ?? "a Docker image"}
      </h1>
      <p className="mb-8 text-muted-foreground">
        {template
          ? template.kind === "database"
            ? `Runs ${template.image}. The panel makes the passwords for you.`
            : `Runs ${template.image}.`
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
          defaultValue={template?.id}
          hint="Other services use this name to connect. Lowercase letters, numbers and hyphens."
        />
        {!template && <CustomFields />}
        <Field
          label="Public port (optional)"
          name="public_port"
          type="number"
          min={1}
          max={65535}
          className="w-32"
          defaultValue={
            template?.kind === "app" ? String(template.port) : undefined
          }
          hint="Opens this port on your server to the whole internet, without HTTPS. Leave it empty to keep the service private."
        />
      </ActionForm>
    </div>
  )
}

function CustomFields() {
  return (
    <>
      <Field
        label="Docker image"
        name="image"
        required
        maxLength={255}
        autoComplete="off"
        autoCapitalize="none"
        placeholder="nginx:latest"
      />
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
      <TextField
        label="Environment variables (optional)"
        name="variables"
        rows={4}
        placeholder={"NAME=value"}
        hint="One per line"
      />
    </>
  )
}
