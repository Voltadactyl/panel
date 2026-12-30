import type { Metadata } from "next"
import Link from "next/link"
import { Suspense } from "react"

import { addNode } from "@/app/actions"
import { ActionForm, Field } from "@/components/action-form"
import { Command } from "@/components/command"
import { LoadError } from "@/components/load-error"
import { authedApi } from "@/lib/session"

export const metadata: Metadata = { title: "Add node" }

export default function NewNodePage() {
  return (
    <div className="max-w-xl">
      <Link
        href="/admin/nodes"
        className="text-sm font-medium underline underline-offset-4"
      >
        Back to nodes
      </Link>
      <h1 className="wordmark mt-4 mb-3 text-4xl">Add node</h1>
      <p className="mb-10 text-muted-foreground">
        Connect another Linux server, so you can run services on it. The panel
        reaches it over SSH.
      </p>
      <Suspense fallback={<p className="text-muted-foreground">Loading…</p>}>
        <Steps />
      </Suspense>
    </div>
  )
}

async function Steps() {
  const key = await authedApi<{ authorized_key: string }>("/nodes/key")
  if (!key.ok) return <LoadError message={key.error} />

  return (
    <ol className="grid grid-cols-1 gap-10">
      <Step title="1. Install Docker on the new server">
        <p className="mb-4 text-muted-foreground">
          Skip this if it already has Docker.
        </p>
        <Command
          label="install Docker"
          text="curl -fsSL https://get.docker.com | sh"
        />
      </Step>
      <Step title="2. Let the panel in">
        <p className="mb-4 text-muted-foreground">
          Run this on the new server, as root or a user in the docker group. The
          key gives the panel full control over Docker there.
        </p>
        <Command
          label="let the panel in"
          text={`mkdir -p ~/.ssh && printf '\\n%s\\n' '${key.data.authorized_key}' >> ~/.ssh/authorized_keys && chmod 700 ~/.ssh && chmod 600 ~/.ssh/authorized_keys`}
        />
      </Step>
      <Step title="3. Connect">
        <ActionForm action={addNode} submitLabel="Connect" className="mt-4">
          <Field
            label="Name"
            name="name"
            required
            maxLength={40}
            autoComplete="off"
            placeholder="Berlin"
          />
          <div className="grid gap-5 sm:grid-cols-[1fr_7rem]">
            <Field
              label="IP address or hostname"
              name="host"
              required
              maxLength={253}
              autoComplete="off"
              autoCapitalize="none"
              spellCheck={false}
              placeholder="203.0.113.10"
            />
            <Field
              label="SSH port"
              name="port"
              type="number"
              min={1}
              max={65535}
              required
              defaultValue="22"
            />
          </div>
          <Field
            label="User"
            name="username"
            required
            maxLength={32}
            autoComplete="off"
            autoCapitalize="none"
            spellCheck={false}
            defaultValue="root"
            hint="The user you ran the command as"
          />
        </ActionForm>
      </Step>
    </ol>
  )
}

function Step({
  title,
  children,
}: {
  title: string
  children: React.ReactNode
}) {
  return (
    <li>
      <h2 className="mb-1 text-xl font-bold">{title}</h2>
      {children}
    </li>
  )
}
