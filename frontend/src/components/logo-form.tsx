"use client"

import { saveLogo } from "@/app/actions"
import { ActionForm, Field } from "@/components/action-form"

const MOST = 500 * 1000

export function LogoForm() {
  return (
    <ActionForm
      action={saveLogo}
      submitLabel="Upload logo"
      savedMessage="Saved"
    >
      <Field
        label="Logo"
        name="logo"
        type="file"
        required
        accept="image/png,image/jpeg,image/webp"
        hint="A square PNG, JPEG or WebP image of up to 500 KB"
        onChange={({ target }) => {
          const file = target.files?.[0]
          target.setCustomValidity(
            file && file.size > MOST ? "Use an image of up to 500 KB." : ""
          )
          target.reportValidity()
        }}
      />
    </ActionForm>
  )
}
