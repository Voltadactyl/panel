"use client"

import { useTranslate } from "@tolgee/react"
import { ActionForm, Field } from "@/components/action-form"
import type { FormState } from "@/app/actions"

const MOST = 1024 * 1024

/** Imports an egg from a link or a file. */
export function EggForm({
  action,
}: {
  action: (form: FormData) => Promise<FormState>
}) {
  const { t } = useTranslate()

  return (
    <ActionForm
      action={action}
      submitLabel={t("Import egg")}
      savedMessage={t("Imported")}
      className="max-w-md"
    >
      <Field
        label={t("Link")}
        name="url"
        type="url"
        maxLength={1000}
        autoComplete="off"
        placeholder="https://github.com/…/egg-rust.json"
        hint={t("The egg's page on GitHub works too.")}
      />
      <Field
        label={t("Or a file")}
        name="file"
        type="file"
        accept=".json,.yaml,.yml,application/json"
        hint={t("Used instead of the link")}
        onChange={({ target }) => {
          const file = target.files?.[0]
          target.setCustomValidity(
            file && file.size > MOST ? t("Use an egg of up to 1 MB.") : ""
          )
          target.reportValidity()
        }}
      />
    </ActionForm>
  )
}
