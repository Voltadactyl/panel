import { getTranslate, title } from "@/lib/tolgee-server"
import { redirect } from "next/navigation"
import { Suspense } from "react"

import { setUp } from "@/app/actions"
import { NewAccountFields } from "@/components/account-fields"
import { ActionForm } from "@/components/action-form"
import { LoadError } from "@/components/load-error"
import { SetupStep } from "@/components/setup-step"
import { getSession } from "@/lib/session"

export const generateMetadata = title("Set up")

export default async function SetupPage() {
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
  if (session.data.user) redirect("/")
  if (!session.data.setup_required) redirect("/login")

  return (
    <>
      <SetupStep step={1} title={t("Welcome")}>
        {t(
          "Start with your own account. It's the first one, so it becomes the admin."
        )}
      </SetupStep>
      <ActionForm action={setUp} submitLabel={t("Create account and continue")}>
        <NewAccountFields />
      </ActionForm>
    </>
  )
}
