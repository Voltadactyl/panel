"use client"

import { useTranslate } from "@tolgee/react"
import { useState } from "react"

import { addAccount } from "@/app/actions"
import { NewAccountFields } from "@/components/account-fields"
import { ActionForm, Choice } from "@/components/action-form"
import { Button } from "@/components/ui/button"
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
  DialogTrigger,
} from "@/components/ui/dialog"

export function AddAccountDialog() {
  const { t } = useTranslate()

  const [open, setOpen] = useState(false)

  return (
    <Dialog open={open} onOpenChange={setOpen}>
      <DialogTrigger render={<Button size="lg" className="px-4" />}>
        {t("Add account")}
      </DialogTrigger>
      <DialogContent className="max-h-[calc(100dvh-2rem)] overflow-y-auto p-5 sm:max-w-md">
        <DialogHeader>
          <DialogTitle className="text-lg font-bold">
            {t("Add account")}
          </DialogTitle>
          <DialogDescription>
            {t(
              "Members see how busy the server is, and only the services you add them to."
            )}
          </DialogDescription>
        </DialogHeader>
        <ActionForm
          action={addAccount}
          submitLabel={t("Add account")}
          onSuccess={() => setOpen(false)}
        >
          <NewAccountFields />
          <Choice
            type="checkbox"
            name="is_admin"
            value="on"
            label={t("Admin")}
            hint={t("Can also manage services, accounts and panel settings")}
          />
        </ActionForm>
      </DialogContent>
    </Dialog>
  )
}
