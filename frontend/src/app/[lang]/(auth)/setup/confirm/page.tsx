import { getTranslate, title } from "@/lib/tolgee-server"
import { Suspense } from "react"
import Link from "next/link"
import { redirect } from "next/navigation"

import { ConfirmEmail } from "@/components/confirm-email"
import { LoadError } from "@/components/load-error"
import { requireAdmin, SetupStep } from "@/components/setup-step"
import type { Confirmation } from "@/lib/api"
import { authedApi } from "@/lib/session"

export const generateMetadata = title("Set up")

export default async function SetupConfirmPage() {
  const t = await getTranslate()

  return (
    <Suspense
      fallback={<p className="text-muted-foreground">{t("Loading…")}</p>}
    >
      <Content />
    </Suspense>
  )
}

async function Content() {
  const t = await getTranslate()

  const session = await requireAdmin()
  if (!session.ok) return <LoadError message={session.error} />
  if (!session.data.email_enabled) redirect("/setup/email")
  if (session.user.email_confirmed) redirect("/setup/access")
  const confirmation = await authedApi<Confirmation>("/account/confirmation")
  if (!confirmation.ok) return <LoadError message={confirmation.error} />

  return (
    <>
      <SetupStep step={3} title={t("Confirm your email")}>
        {t("This also checks that the mail server works.")}
      </SetupStep>
      <ConfirmEmail {...confirmation.data} />
      <p className="mt-8 text-sm text-muted-foreground">
        {t(
          "No email after a few minutes? Check your spam folder, or go back and check the server details."
        )}
      </p>
      <p className="mt-2">
        <Link
          href="/setup/email"
          className="font-medium underline underline-offset-4"
        >
          {t("Back to email settings")}
        </Link>
      </p>
    </>
  )
}
