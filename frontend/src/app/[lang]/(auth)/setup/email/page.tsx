import { getTranslate, title } from "@/lib/tolgee-server"
import { Suspense } from "react"
import Link from "next/link"

import { setUpEmail } from "@/app/actions"
import { ActionForm } from "@/components/action-form"
import { LoadError } from "@/components/load-error"
import { requireAdmin, SetupStep } from "@/components/setup-step"
import { SmtpFields } from "@/components/smtp-fields"
import type { PanelSettings } from "@/lib/api"
import { authedApi } from "@/lib/session"

export const generateMetadata = title("Set up")

export default async function SetupEmailPage() {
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
  const settings = await authedApi<PanelSettings>("/settings")
  if (!settings.ok) return <LoadError message={settings.error} />

  return (
    <>
      <SetupStep step={2} title={t("Set up email")}>
        {t(
          "The panel sends confirmation codes through your mail server. Your email provider lists these details as its SMTP settings."
        )}
      </SetupStep>
      <ActionForm
        action={setUpEmail}
        submitLabel={t("Save and send me a code")}
      >
        <SmtpFields smtp={settings.data.smtp} />
      </ActionForm>
      <p className="mt-8 text-sm text-muted-foreground">
        {t(
          "You can do this later in the admin panel. Until then, only you can add accounts."
        )}
      </p>
      <p className="mt-2">
        <Link href="/" className="font-medium underline underline-offset-4">
          {t("Skip and open the panel")}
        </Link>
      </p>
    </>
  )
}
