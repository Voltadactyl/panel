import { getTranslate, T, title } from "@/lib/tolgee-server"
import Link from "next/link"
import { redirect } from "next/navigation"
import { Suspense } from "react"

import { signUp } from "@/app/actions"
import { NewAccountFields } from "@/components/account-fields"
import { ActionForm } from "@/components/action-form"
import { Captcha } from "@/components/captcha"
import { LoadError } from "@/components/load-error"
import { getSession } from "@/lib/session"

export const generateMetadata = title("Sign up")

export default async function SignUpPage() {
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
  if (session.data.setup_required) redirect("/setup")

  return (
    <>
      <h1 className="wordmark mb-8 text-3xl">{t("Sign up")}</h1>
      {session.data.signup_enabled ? (
        <ActionForm action={signUp} submitLabel={t("Sign up")}>
          <NewAccountFields />
          {session.data.captcha && <Captcha {...session.data.captcha} />}
        </ActionForm>
      ) : (
        <p className="text-muted-foreground">
          {t(
            "Sign-up is closed on this panel. Ask its admin to add an account for you."
          )}
        </p>
      )}
      <p className="mt-8 text-muted-foreground">
        <T
          keyName={"Already have an account? <link>Log in</link>"}
          params={{
            link: (
              <Link
                href="/login"
                className="font-medium text-foreground underline underline-offset-4"
              />
            ),
          }}
        />
      </p>
    </>
  )
}
