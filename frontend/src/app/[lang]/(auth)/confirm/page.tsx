import { getTranslate, title } from "@/lib/tolgee-server"
import { redirect } from "next/navigation"
import { Suspense } from "react"

import { ConfirmEmail } from "@/components/confirm-email"
import { EmailForm } from "@/components/email-form"
import { LoadError } from "@/components/load-error"
import { LogOutButton } from "@/components/log-out-button"
import type { Confirmation } from "@/lib/api"
import { authedApi, getSession } from "@/lib/session"

export const generateMetadata = title("Confirm your email")

export default async function ConfirmPage() {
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

  const session = await getSession()
  if (!session.ok) return <LoadError message={session.error} />
  if (!session.data.user) redirect("/login")
  if (!session.data.user.must_confirm_email) redirect("/")
  const confirmation = await authedApi<Confirmation>("/account/confirmation")
  if (!confirmation.ok) return <LoadError message={confirmation.error} />

  return (
    <>
      <h1 className="wordmark mb-4 text-3xl">{t("Confirm your email")}</h1>
      <ConfirmEmail {...confirmation.data} />
      <details className="mt-10 border-t pt-5">
        <summary className="cursor-pointer font-medium">
          {t("Use a different email")}
        </summary>
        <div className="mt-5">
          <EmailForm />
        </div>
      </details>
      <LogOutButton className="mt-5 font-medium underline underline-offset-4" />
    </>
  )
}
