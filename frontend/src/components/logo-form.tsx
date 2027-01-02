"use client"

import { useTranslate } from "@tolgee/react"
import { saveLogo } from "@/app/actions"
import { ActionForm, Field } from "@/components/action-form"

const MOST = 500 * 1000

export function LogoForm() {
  const { t } = useTranslate()

  return (
    <ActionForm
      action={saveLogo}
      submitLabel={t("Upload logo")}
      savedMessage={t("Saved")}
    >
      <Field
        label={t("Logo")}
        name="logo"
        type="file"
        required
        accept="image/png,image/jpeg,image/webp"
        hint={t("A square PNG, JPEG or WebP image of up to 500 KB")}
        onChange={({ target }) => {
          const file = target.files?.[0]
          target.setCustomValidity(
            file && file.size > MOST ? t("Use an image of up to 500 KB.") : ""
          )
          target.reportValidity()
        }}
      />
    </ActionForm>
  )
}
