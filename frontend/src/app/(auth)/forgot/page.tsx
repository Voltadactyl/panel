import type { Metadata } from "next"
import Link from "next/link"
import { Suspense } from "react"

import { ForgotPassword } from "@/components/forgot-password"
import { LoadError } from "@/components/load-error"
import { getSession } from "@/lib/session"

export const metadata: Metadata = { title: "Choose a new password" }

export default function ForgotPage() {
  return (
    <Suspense fallback={<p className="text-muted-foreground">Loading…</p>}>
      <Content />
    </Suspense>
  )
}

async function Content() {
  const session = await getSession()
  if (!session.ok) return <LoadError message={session.error} />

  return (
    <>
      <h1 className="wordmark mb-4 text-3xl">Forgot your password?</h1>
      <ForgotPassword
        canEmail={session.data.email_enabled}
        captcha={session.data.captcha}
      />
      <p className="mt-4">
        <Link
          href="/login"
          className="font-medium underline underline-offset-4"
        >
          Back to login
        </Link>
      </p>
    </>
  )
}
