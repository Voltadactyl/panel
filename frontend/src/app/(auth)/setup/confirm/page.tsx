import type { Metadata } from "next"
import { Suspense } from "react"
import Link from "next/link"
import { redirect } from "next/navigation"

import { ConfirmEmail } from "@/components/confirm-email"
import { LoadError } from "@/components/load-error"
import { requireAdmin, SetupStep } from "@/components/setup-step"
import type { Confirmation } from "@/lib/api"
import { authedApi } from "@/lib/session"

export const metadata: Metadata = { title: "Set up" }

export default function SetupConfirmPage() {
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
  if (session.user.email_confirmed) redirect("/setup/access")
  const confirmation = await authedApi<Confirmation>("/account/confirmation")
  if (!confirmation.ok) return <LoadError message={confirmation.error} />

  return (
    <>
      <SetupStep step={3} title="Confirm your email">
        This also checks that the mail server works.
      </SetupStep>
      <ConfirmEmail {...confirmation.data} />
      <p className="mt-8 text-sm text-muted-foreground">
        No email after a few minutes? Check your spam folder, or go back and
        check the server details.
      </p>
      <p className="mt-2">
        <Link
          href="/setup/email"
          className="font-medium underline underline-offset-4"
        >
          Back to email settings
        </Link>
      </p>
    </>
  )
}
