"use client"

import { useTranslate } from "@tolgee/react"
import { useState } from "react"

import {
  startTwoFactor,
  turnOffTwoFactor,
  turnOnTwoFactor,
} from "@/app/actions"
import { ActionForm, Field } from "@/components/action-form"
import { CodeField } from "@/components/code-field"
import { Copyable } from "@/components/copyable"
import { Button } from "@/components/ui/button"

/** Turns two-factor login on or off for the logged-in account. */
export function TwoFactor({ isOn }: { isOn: boolean }) {
  const { t } = useTranslate()

  const [app, setApp] = useState<{ secret: string; qr: string }>()
  const [codes, setCodes] = useState<string[]>()

  if (codes) {
    return (
      <div className="bg-muted p-5" role="status">
        <p className="font-semibold">{t("Two-factor login is on")}</p>
        <p className="mt-1 mb-4 text-sm text-muted-foreground">
          {t(
            "Save these recovery codes somewhere safe. Each one works once if you lose your phone. They won't be shown again."
          )}
        </p>
        <pre className="mb-4 columns-1 font-mono text-sm leading-7 sm:columns-2">
          {codes.join("\n")}
        </pre>
        <div className="flex flex-wrap gap-2">
          <a
            href={`data:text/plain,${encodeURIComponent(codes.join("\n"))}`}
            download="recovery-codes.txt"
            className="inline-flex h-8 items-center rounded-lg border bg-background px-2.5 text-sm font-medium hover:bg-muted"
          >
            {t("Download")}
          </a>
          <Button onClick={() => setCodes(undefined)}>
            {t("I saved them")}
          </Button>
        </div>
      </div>
    )
  }

  if (isOn) {
    return (
      <>
        <p className="mb-5 font-semibold">{t("Two-factor login is on")}</p>
        <ActionForm action={turnOffTwoFactor} submitLabel={t("Turn off")}>
          <CurrentPassword />
        </ActionForm>
      </>
    )
  }

  if (app) {
    return (
      <div className="grid gap-5">
        <p className="text-muted-foreground">
          {t(
            "Scan this with an authenticator app, such as Google Authenticator, Aegis or 1Password. Then enter the code it shows."
          )}
        </p>
        {/* eslint-disable-next-line @next/next/no-img-element -- made for this visit only */}
        <img
          src={app.qr}
          alt={t("QR code for your authenticator app")}
          width={200}
          height={200}
          className="size-50 border"
        />
        <dl className="border-t">
          <Copyable
            label={t("Or type this")}
            value={app.secret}
            secret={false}
          />
        </dl>
        <ActionForm
          key="code"
          action={async (form) => {
            const result = await turnOnTwoFactor(form)
            setCodes(result.codes)
            if (result.codes) setApp(undefined)
            return result
          }}
          submitLabel={t("Turn on")}
        >
          <CodeField />
        </ActionForm>
      </div>
    )
  }

  return (
    <ActionForm
      action={async (form) => {
        const { secret, qr, ...state } = await startTwoFactor(form)
        if (secret && qr) setApp({ secret, qr })
        return state
      }}
      submitLabel={t("Set up")}
    >
      <CurrentPassword />
    </ActionForm>
  )
}

function CurrentPassword() {
  const { t } = useTranslate()

  return (
    <Field
      label={t("Current password")}
      name="current_password"
      type="password"
      required
      autoComplete="current-password"
    />
  )
}
