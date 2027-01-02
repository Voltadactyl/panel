"use client"

import { useTranslate } from "@tolgee/react"
import { useEffect, useState } from "react"

import { saveCaptcha } from "@/app/actions"
import { ActionForm, Field, SelectField } from "@/components/action-form"
import { Captcha } from "@/components/captcha"
import type { Captcha as Settings } from "@/lib/api"

/** Sets up a captcha. You solve one with the new keys first, so that they can't lock you out. */
export function CaptchaSettings({ current }: { current: Settings | null }) {
  const { t } = useTranslate()

  const [provider, setProvider] = useState<Settings["provider"]>(
    current?.provider ?? "turnstile"
  )
  const [siteKey, setSiteKey] = useState(current?.site_key ?? "")
  const [tried, setTried] = useState("")

  // Waits until the key is typed in full.
  useEffect(() => {
    const timer = setTimeout(() => setTried(siteKey.trim()), 600)
    return () => clearTimeout(timer)
  }, [siteKey])

  return (
    <ActionForm
      action={saveCaptcha}
      submitLabel={t("Save captcha")}
      savedMessage={t("Saved")}
    >
      <SelectField
        label={t("Provider")}
        name="provider"
        defaultValue={provider}
        onChange={(value) => setProvider(value as Settings["provider"])}
      >
        <option value="turnstile">{t("Cloudflare Turnstile")}</option>
        <option value="hcaptcha">{t("hCaptcha")}</option>
        <option value="recaptcha">{t("Google reCAPTCHA v2")}</option>
      </SelectField>
      <Field
        label={t("Site key")}
        name="site_key"
        required
        maxLength={200}
        autoComplete="off"
        spellCheck={false}
        defaultValue={current?.site_key}
        onChange={({ target }) => setSiteKey(target.value)}
      />
      <Field
        label={t("Secret key")}
        name="secret_password"
        type="password"
        required
        maxLength={200}
        autoComplete="off"
        hint={t(
          "The provider gives you both keys when you add this panel's domain there."
        )}
      />
      {tried.length >= 10 && (
        <div className="grid gap-2">
          <p className="text-sm font-medium">{t("Try it")}</p>
          <Captcha
            key={provider + tried}
            provider={provider}
            site_key={tried}
          />
        </div>
      )}
    </ActionForm>
  )
}
