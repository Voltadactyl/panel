"use client"

import { useTranslate } from "@tolgee/react"
import { useId, useState } from "react"

import type { FormState } from "@/app/actions"
import { ActionForm, Field } from "@/components/action-form"
import { Button } from "@/components/ui/button"
import {
  Dialog,
  DialogContent,
  DialogHeader,
  DialogTitle,
  DialogTrigger,
} from "@/components/ui/dialog"

/** Chooses one of the groups there are, or a new one. */
export function GroupField({
  groups,
  defaultValue,
}: {
  groups: string[]
  defaultValue?: string
}) {
  const { t } = useTranslate()
  const id = useId()

  return (
    <>
      <Field
        label={t("Group")}
        name="group"
        list={id}
        maxLength={50}
        autoComplete="off"
        defaultValue={defaultValue}
        hint={t("Choose one or type a new name.")}
      />
      <datalist id={id}>
        {groups.map((group) => (
          <option key={group} value={group} />
        ))}
      </datalist>
    </>
  )
}

export function GroupDialog({
  action,
  group,
  groups,
}: {
  action: (form: FormData) => Promise<FormState>
  group: string | null
  groups: string[]
}) {
  const { t } = useTranslate()
  const [open, setOpen] = useState(false)

  return (
    <Dialog open={open} onOpenChange={setOpen}>
      <DialogTrigger render={<Button variant="outline" size="sm" />}>
        {t("Change group")}
      </DialogTrigger>
      <DialogContent className="p-5 sm:max-w-md">
        <DialogHeader>
          <DialogTitle className="text-lg font-bold">
            {t("Change group")}
          </DialogTitle>
        </DialogHeader>
        <ActionForm
          action={action}
          submitLabel={t("Save")}
          onSuccess={() => setOpen(false)}
        >
          <GroupField groups={groups} defaultValue={group ?? undefined} />
        </ActionForm>
      </DialogContent>
    </Dialog>
  )
}
