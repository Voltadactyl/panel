"use client"

import { useState } from "react"

import { forgotPassword, resetPassword } from "@/app/actions"
import { ActionForm, Field } from "@/components/action-form"
import { Captcha } from "@/components/captcha"
import { CodeField } from "@/components/code-field"
import type { Captcha as CaptchaSettings } from "@/lib/api"

/** Asks for a code by email, and then for a new password. */
export function ForgotPassword({
  canEmail,
  captcha,
}: {
  canEmail: boolean
  captcha: CaptchaSettings | null
}) {
  const [username, setUsername] = useState("")
  const [step, setStep] = useState<"ask" | "sent" | "has code">(
    canEmail ? "ask" : "has code"
  )

  if (step === "ask") {
    return (
      <>
        <p className="mb-6 text-muted-foreground">
          We&apos;ll email you a code to choose a new one.
        </p>
        <ActionForm
          key="ask"
          action={async (form) => {
            const state = await forgotPassword(form)
            if (state.saved) {
              setUsername(String(form.get("username")))
              setStep("sent")
            }
            return state
          }}
          submitLabel="Send code"
        >
          <Username />
          {captcha && <Captcha {...captcha} />}
        </ActionForm>
        <button
          type="button"
          onClick={() => setStep("has code")}
          className="mt-8 font-medium underline underline-offset-4"
        >
          I already have a code
        </button>
      </>
    )
  }

  return (
    <>
      <p className="mb-6 text-muted-foreground">
        {step === "sent"
          ? "If this account has a confirmed email address, a code is on its way. It works for 15 minutes."
          : canEmail
            ? "Enter the code from the email, or the one an admin gave you."
            : "This panel can't send email. Ask an admin for a code, which they can make in the admin panel."}
      </p>
      <ActionForm
        key="reset"
        action={resetPassword}
        submitLabel="Change password"
      >
        <Username defaultValue={username} />
        <CodeField />
        <Field
          label="New password"
          name="new_password"
          type="password"
          required
          autoComplete="new-password"
          hint="At least 12 characters"
        />
      </ActionForm>
      {canEmail && (
        <button
          type="button"
          onClick={() => setStep("ask")}
          className="mt-8 font-medium underline underline-offset-4"
        >
          Send a new code
        </button>
      )}
    </>
  )
}

function Username({ defaultValue }: { defaultValue?: string }) {
  return (
    <Field
      label="Username or email"
      name="username"
      required
      defaultValue={defaultValue}
      autoComplete="username"
      autoCapitalize="none"
      spellCheck={false}
    />
  )
}
