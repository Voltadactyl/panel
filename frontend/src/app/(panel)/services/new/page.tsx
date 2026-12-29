import type { Metadata } from "next"
import Link from "next/link"
import { Suspense } from "react"

import { LoadError } from "@/components/load-error"
import type { Template } from "@/lib/api"
import { authedApi } from "@/lib/session"

export const metadata: Metadata = { title: "Add service" }

export default function NewServicePage() {
  return (
    <>
      <h1 className="wordmark mb-10 text-4xl">Add service</h1>
      <Suspense
        fallback={<p className="text-muted-foreground">Loading templates…</p>}
      >
        <Templates />
      </Suspense>
    </>
  )
}

async function Templates() {
  const result = await authedApi<Template[]>("/templates")
  if (!result.ok) return <LoadError message={result.error} />
  const ofKind = (kind: Template["kind"]) =>
    result.data.filter((template) => template.kind === kind)

  return (
    <div className="grid gap-12">
      <Group title="Databases" choices={ofKind("database")} />
      <Group title="Apps" choices={ofKind("app")} />
      <Group
        title="Your own"
        choices={[
          {
            id: "custom",
            name: "Docker image",
            description: "Run any image from Docker Hub or another registry",
          },
        ]}
      />
    </div>
  )
}

function Group({
  title,
  choices,
}: {
  title: string
  choices: Pick<Template, "id" | "name" | "description">[]
}) {
  return (
    <section>
      <h2 className="mb-2 text-xl font-bold">{title}</h2>
      <ul className="grid gap-x-10 sm:grid-cols-2 lg:grid-cols-3">
        {choices.map(({ id, name, description }) => (
          <li key={id} className="border-b">
            <Link
              href={`/services/new/${id}`}
              className="group block h-full py-4 outline-none focus-visible:ring-3 focus-visible:ring-ring/50"
            >
              <span className="block font-semibold underline-offset-4 group-hover:text-primary group-hover:underline">
                {name}
              </span>
              <span className="block text-sm text-muted-foreground">
                {description}
              </span>
            </Link>
          </li>
        ))}
      </ul>
    </section>
  )
}
