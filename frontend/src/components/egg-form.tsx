"use client"

import { useTranslate } from "@tolgee/react"
import { useState } from "react"

import type { FormState } from "@/app/actions"
import { ActionForm, Field } from "@/components/action-form"
import { GroupField } from "@/components/egg-group"
import { Button } from "@/components/ui/button"
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
  DialogTrigger,
} from "@/components/ui/dialog"

const MOST = 1024 * 1024

/** Imports an egg from a link or a file, or replaces one with a newer version. */
export function EggDialog({
  action,
  url,
  groups = [],
  isUpdate = false,
}: {
  action: (form: FormData) => Promise<FormState>
  /** Where the egg that's replaced is from. */
  url?: string
  /** The groups there are, to put a new egg in. */
  groups?: string[]
  isUpdate?: boolean
}) {
  const { t } = useTranslate()
  const [open, setOpen] = useState(false)
  const label = isUpdate ? t("Update egg") : t("Import egg")

  return (
    <Dialog open={open} onOpenChange={setOpen}>
      <DialogTrigger
        render={
          <Button
            variant={isUpdate ? "outline" : "default"}
            size="lg"
            className="px-4"
          />
        }
      >
        {label}
      </DialogTrigger>
      <DialogContent className="max-h-[calc(100dvh-2rem)] overflow-y-auto p-5 sm:max-w-md">
        <DialogHeader>
          <DialogTitle className="text-lg font-bold">{label}</DialogTitle>
          <DialogDescription>
            {isUpdate
              ? t(
                  "New servers use the new version. The ones you have keep the version they were made with."
                )
              : t(
                  "An egg runs its own script and Docker image on your server, so only import ones you trust."
                )}
          </DialogDescription>
        </DialogHeader>
        <ActionForm
          action={action}
          submitLabel={label}
          onSuccess={() => setOpen(false)}
        >
          <Field
            label={t("Link")}
            name="url"
            type="url"
            maxLength={1000}
            autoComplete="off"
            defaultValue={url}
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
          {!isUpdate && <GroupField groups={groups} />}
        </ActionForm>
      </DialogContent>
    </Dialog>
  )
}
