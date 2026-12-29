import type { Metadata } from "next"
import { redirect } from "next/navigation"
import { Suspense } from "react"

import { AuthForm } from "@/components/auth-form"
import { LoadError } from "@/components/load-error"
import { getSession } from "@/lib/session"

export const metadata: Metadata = { title: "Create the admin account" }

export default function SetupPage() {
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
  if (!session.data.setup_required) redirect("/login")

  return (
    <>
      <h1 className="wordmark mb-3 text-3xl">Create the admin account</h1>
      <p className="mb-8 text-muted-foreground">
        This is the first account, so it becomes the admin. Admins can add more
        accounts later.
      </p>
      <AuthForm mode="setup" />
    </>
  )
}
