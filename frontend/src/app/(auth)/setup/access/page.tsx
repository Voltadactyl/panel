import type { Metadata } from "next"
import { Suspense } from "react"
import { redirect } from "next/navigation"

import { setUpAccess } from "@/app/actions"
import { ActionForm, Choice } from "@/components/action-form"
import { LoadError } from "@/components/load-error"
import { requireAdmin, SetupStep } from "@/components/setup-step"

export const metadata: Metadata = { title: "Set up" }

export default function SetupAccessPage() {
  return (
    <Suspense fallback={<p className="text-muted-foreground">Loading…</p>}>
      <Content />
    </Suspense>
  )
}

async function Content() {
  const session = await requireAdmin()
  if (!session.ok) return <LoadError message={session.error} />
  if (!session.data.email_enabled) redirect("/setup/email")

  return (
    <>
      <SetupStep step={4} title="Who can join?">
        Members can see which services are running and how busy the server is.
        You can change this later in the admin panel.
      </SetupStep>
      <ActionForm action={setUpAccess} submitLabel="Finish and open the panel">
        <fieldset className="grid gap-4">
          <legend className="sr-only">Who can join</legend>
          <Choice
            type="radio"
            name="access"
            value="closed"
            label="Only people I add"
            hint="You create each account in the admin panel"
            defaultChecked={!session.data.signup_enabled}
          />
          <Choice
            type="radio"
            name="access"
            value="open"
            label="Anyone can sign up"
            hint="People create their own account and confirm their email"
            defaultChecked={session.data.signup_enabled}
          />
        </fieldset>
      </ActionForm>
    </>
  )
}
