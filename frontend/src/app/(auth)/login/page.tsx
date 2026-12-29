import type { Metadata } from "next"
import { redirect } from "next/navigation"
import { Suspense } from "react"

import { AuthForm } from "@/components/auth-form"
import { LoadError } from "@/components/load-error"
import { getSession } from "@/lib/session"

export const metadata: Metadata = { title: "Log in" }

export default function LoginPage() {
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
      <h1 className="wordmark mb-8 text-3xl">Log in</h1>
      <AuthForm mode="login" />
    </>
  )
}
