import type { Metadata } from "next"
import Link from "next/link"
import { redirect } from "next/navigation"
import { Suspense } from "react"

import { logInWithCode } from "@/app/actions"
import { ActionForm } from "@/components/action-form"
import { CodeField } from "@/components/code-field"
import { readTicket } from "@/lib/session"

export const metadata: Metadata = { title: "Enter your code" }

export default function LoginCodePage() {
  return (
    <Suspense fallback={<p className="text-muted-foreground">Loading…</p>}>
      <Content />
    </Suspense>
  )
}

async function Content() {
  if (!(await readTicket())) redirect("/login")

  return (
    <>
      <h1 className="wordmark mb-8 text-3xl">Enter your code</h1>
      <ActionForm action={logInWithCode} submitLabel="Log in">
        <CodeField
          autoFocus
          maxLength={19}
          hint="From your authenticator app. You can also use a recovery code."
        />
      </ActionForm>
      <p className="mt-8">
        <Link
          href="/login"
          className="font-medium underline underline-offset-4"
        >
          Start again
        </Link>
      </p>
    </>
  )
}
