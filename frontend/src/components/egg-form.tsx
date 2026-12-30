"use client"

import { ActionForm, Field } from "@/components/action-form"
import type { FormState } from "@/app/actions"

const MOST = 1024 * 1024

/** Imports an egg from a link or a file. */
export function EggForm({
  action,
}: {
  action: (form: FormData) => Promise<FormState>
}) {
  return (
    <ActionForm
      action={action}
      submitLabel="Import egg"
      savedMessage="Imported"
      className="max-w-md"
    >
      <Field
        label="Link"
        name="url"
        type="url"
        maxLength={1000}
        autoComplete="off"
        placeholder="https://github.com/…/egg-rust.json"
        hint="The egg's page on GitHub works too."
      />
      <Field
        label="Or a file"
        name="file"
        type="file"
        accept=".json,.yaml,.yml,application/json"
        hint="Used instead of the link"
        onChange={({ target }) => {
          const file = target.files?.[0]
          target.setCustomValidity(
            file && file.size > MOST ? "Use an egg of up to 1 MB." : ""
          )
          target.reportValidity()
        }}
      />
    </ActionForm>
  )
}
