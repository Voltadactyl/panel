import type { Metadata } from "next"
import Link from "next/link"
import { redirect } from "next/navigation"
import { Suspense } from "react"

import { signUp } from "@/app/actions"
import { NewAccountFields } from "@/components/account-fields"
import { ActionForm } from "@/components/action-form"
import { Captcha } from "@/components/captcha"
import { LoadError } from "@/components/load-error"
import { getSession } from "@/lib/session"

export const metadata: Metadata = { title: "Sign up" }

export default function SignUpPage() {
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
  if (session.data.setup_required) redirect("/setup")

  return (
    <>
      <h1 className="wordmark mb-8 text-3xl">Sign up</h1>
      {session.data.signup_enabled ? (
        <ActionForm action={signUp} submitLabel="Sign up">
          <NewAccountFields />
          {session.data.captcha && <Captcha {...session.data.captcha} />}
        </ActionForm>
      ) : (
        <p className="text-muted-foreground">
          Sign-up is closed on this panel. Ask its admin to add an account for
          you.
        </p>
      )}
      <p className="mt-8 text-muted-foreground">
        Already have an account?{" "}
        <Link
          href="/login"
          className="font-medium text-foreground underline underline-offset-4"
        >
          Log in
        </Link>
      </p>
    </>
  )
}
