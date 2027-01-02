import { getTranslate, title } from "@/lib/tolgee-server"
import { Suspense } from "react"
import { redirect } from "next/navigation"

import { setUpAccess } from "@/app/actions"
import { ActionForm, Choice } from "@/components/action-form"
import { LoadError } from "@/components/load-error"
import { requireAdmin, SetupStep } from "@/components/setup-step"

export const generateMetadata = title("Set up")

export default async function SetupAccessPage() {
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

  return (
    <>
      <SetupStep step={4} title={t("Who can join?")}>
        {t(
          "Members can see which services are running and how busy the server is. You can change this later in the admin panel."
        )}
      </SetupStep>
      <ActionForm
        action={setUpAccess}
        submitLabel={t("Finish and open the panel")}
      >
        <fieldset className="grid gap-4">
          <legend className="sr-only">{t("Who can join")}</legend>
          <Choice
            type="radio"
            name="access"
            value="closed"
            label={t("Only people I add")}
            hint={t("You create each account in the admin panel")}
            defaultChecked={!session.data.signup_enabled}
          />
          <Choice
            type="radio"
            name="access"
            value="open"
            label={t("Anyone can sign up")}
            hint={t("People create their own account and confirm their email")}
            defaultChecked={session.data.signup_enabled}
          />
        </fieldset>
      </ActionForm>
    </>
  )
}
