import type { Metadata } from "next"
import Link from "next/link"
import { redirect } from "next/navigation"
import { Suspense } from "react"

import { logIn } from "@/app/actions"
import { ActionForm, Field } from "@/components/action-form"
import { Captcha } from "@/components/captcha"
import { LoadError } from "@/components/load-error"
import { getSession } from "@/lib/session"

export const metadata: Metadata = { title: "Log in" }

export default function LoginPage({ searchParams }: PageProps<"/login">) {
  return (
    <Suspense fallback={<p className="text-muted-foreground">Loading…</p>}>
      <Content searchParams={searchParams} />
    </Suspense>
  )
}

async function Content({
  searchParams,
}: Pick<PageProps<"/login">, "searchParams">) {
  const session = await getSession()
  if (!session.ok) return <LoadError message={session.error} />
  if (session.data.user) redirect("/")
  if (session.data.setup_required) redirect("/setup")

  const { changed } = await searchParams

  return (
    <>
      <h1 className="wordmark mb-8 text-3xl">Log in</h1>
      {changed !== undefined && (
        <p role="status" className="mb-6 bg-muted p-4">
          Your password was changed. Log in with the new one.
        </p>
      )}
      <ActionForm action={logIn} submitLabel="Log in">
        <Field
          label="Username or email"
          name="username"
          required
          autoComplete="username"
          autoCapitalize="none"
          spellCheck={false}
        />
        <Field
          label="Password"
          name="password"
          type="password"
          required
          autoComplete="current-password"
        />
        {session.data.captcha && <Captcha {...session.data.captcha} />}
      </ActionForm>
      <p className="mt-8">
        <Link
          href="/forgot"
          className="font-medium underline underline-offset-4"
        >
          Forgot your password?
        </Link>
      </p>
      {session.data.signup_enabled && (
        <p className="mt-4 text-muted-foreground">
          No account yet?{" "}
          <Link
            href="/signup"
            className="font-medium text-foreground underline underline-offset-4"
          >
            Sign up
          </Link>
        </p>
      )}
    </>
  )
}
