"use client"

import { useActionState, useId, useState } from "react"

import { addApp, type AddAppState } from "@/app/actions"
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
import { Input } from "@/components/ui/input"
import { Label } from "@/components/ui/label"

export function AddAppDialog() {
  const [open, setOpen] = useState(false)

  return (
    <Dialog open={open} onOpenChange={setOpen}>
      <DialogTrigger render={<Button size="lg" className="px-4" />}>
        Add app
      </DialogTrigger>
      <DialogContent>
        <DialogHeader>
          <DialogTitle className="text-lg font-bold">Add app</DialogTitle>
          <DialogDescription>
            This saves the app&apos;s settings. It won&apos;t start a container
            yet.
          </DialogDescription>
        </DialogHeader>
        <AddAppForm onAdded={() => setOpen(false)} />
      </DialogContent>
    </Dialog>
  )
}

function AddAppForm({ onAdded }: { onAdded: () => void }) {
  const id = useId()
  const [state, action, pending] = useActionState(
    async (_: AddAppState, form: FormData) => {
      const next = await addApp(form)
      if (!next.error) onAdded()
      return next
    },
    {}
  )

  return (
    <form action={action} className="grid gap-4">
      <div className="grid gap-2">
        <Label htmlFor={`${id}-name`}>Name</Label>
        <Input
          id={`${id}-name`}
          name="name"
          required
          maxLength={40}
          autoComplete="off"
          autoCapitalize="none"
          defaultValue={state.values?.name}
          aria-describedby={`${id}-hint`}
        />
        <p id={`${id}-hint`} className="text-xs text-muted-foreground">
          Lowercase letters, numbers and hyphens
        </p>
      </div>
      <div className="grid gap-2">
        <Label htmlFor={`${id}-image`}>Docker image</Label>
        <Input
          id={`${id}-image`}
          name="image"
          required
          maxLength={255}
          autoComplete="off"
          autoCapitalize="none"
          placeholder="nginx:latest"
          defaultValue={state.values?.image}
        />
      </div>
      <div className="grid gap-2">
        <Label htmlFor={`${id}-port`}>Port the app listens on</Label>
        <Input
          id={`${id}-port`}
          name="port"
          type="number"
          min={1}
          max={65535}
          required
          placeholder="80"
          defaultValue={state.values?.port}
          className="w-28"
        />
      </div>
      {state.error && (
        <p role="alert" className="text-destructive">
          {state.error}
        </p>
      )}
      <DialogFooter>
        <Button type="submit" disabled={pending}>
          {pending ? "Adding…" : "Add app"}
        </Button>
      </DialogFooter>
    </form>
  )
}
