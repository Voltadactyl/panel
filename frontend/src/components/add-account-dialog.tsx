"use client"

import { useActionState, useState } from "react"

import { type AccountState, addAccount } from "@/app/actions"
import { AccountFields } from "@/components/account-fields"
import { Button } from "@/components/ui/button"
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
  DialogTrigger,
} from "@/components/ui/dialog"

export function AddAccountDialog() {
  const [open, setOpen] = useState(false)

  return (
    <Dialog open={open} onOpenChange={setOpen}>
      <DialogTrigger render={<Button size="lg" className="px-4" />}>
        Add account
      </DialogTrigger>
      <DialogContent>
        <DialogHeader>
          <DialogTitle className="text-lg font-bold">Add account</DialogTitle>
          <DialogDescription>
            Every account can manage apps and see the server.
          </DialogDescription>
        </DialogHeader>
        <AddAccountForm onAdded={() => setOpen(false)} />
      </DialogContent>
    </Dialog>
  )
}

function AddAccountForm({ onAdded }: { onAdded: () => void }) {
  const [state, action, pending] = useActionState(
    async (_: AccountState, form: FormData) => {
      const next = await addAccount(form)
      if (!next.error) onAdded()
      return next
    },
    {}
  )

  return (
    <form action={action} className="grid gap-4">
      <AccountFields state={state} isNew />
      <label className="flex items-start gap-2.5">
        <input
          type="checkbox"
          name="is_admin"
          defaultChecked={state.isAdmin}
          className="mt-0.5 size-4 accent-primary"
        />
        <span>
          <span className="font-medium">Admin</span>
          <span className="block text-muted-foreground">
            Can also add, change and remove accounts
          </span>
        </span>
      </label>
      <DialogFooter>
        <Button type="submit" disabled={pending}>
          {pending ? "Adding…" : "Add account"}
        </Button>
      </DialogFooter>
    </form>
  )
}
