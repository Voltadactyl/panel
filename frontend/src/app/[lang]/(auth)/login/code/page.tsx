import { getTranslate, title } from "@/lib/tolgee-server"
import Link from "next/link"
import { redirect } from "next/navigation"
import { Suspense } from "react"

import { logInWithCode } from "@/app/actions"
import { ActionForm } from "@/components/action-form"
import { CodeField } from "@/components/code-field"
import { readTicket } from "@/lib/session"

export const generateMetadata = title("Enter your code")

export default async function LoginCodePage() {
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

  if (!(await readTicket())) redirect("/login")

  return (
    <>
      <h1 className="wordmark mb-8 text-3xl">{t("Enter your code")}</h1>
      <ActionForm action={logInWithCode} submitLabel={t("Log in")}>
        <CodeField
          autoFocus
          maxLength={19}
          hint={t(
            "From your authenticator app. You can also use a recovery code."
          )}
        />
      </ActionForm>
      <p className="mt-8">
        <Link
          href="/login"
          className="font-medium underline underline-offset-4"
        >
          {t("Start again")}
        </Link>
      </p>
    </>
  )
}
