import type { Metadata } from "next"
import { redirect } from "next/navigation"
import { Suspense } from "react"

import { setUp } from "@/app/actions"
import { NewAccountFields } from "@/components/account-fields"
import { ActionForm } from "@/components/action-form"
import { LoadError } from "@/components/load-error"
import { SetupStep } from "@/components/setup-step"
import { getSession } from "@/lib/session"

export const metadata: Metadata = { title: "Set up" }

export default function SetupPage() {
  return (
    <Suspense fallback={<p className="text-muted-foreground">Loading…</p>}>
      <Content />
    </Suspense>
  )
}

async function Content() {
  const session = await getSession()
  if (!session.ok) return <LoadError message={session.error} />
  if (session.data.user) redirect("/")
  if (!session.data.setup_required) redirect("/login")

  return (
    <>
      <SetupStep step={1} title="Welcome">
        Start with your own account. It&apos;s the first one, so it becomes the
        admin.
      </SetupStep>
      <ActionForm action={setUp} submitLabel="Create account and continue">
        <NewAccountFields />
      </ActionForm>
    </>
  )
}
