"use client"

import { useState } from "react"

import { addApp } from "@/app/actions"
import { ActionForm, Field } from "@/components/action-form"
import { Button } from "@/components/ui/button"
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
  DialogTrigger,
} from "@/components/ui/dialog"

export function AddAppDialog() {
  const [open, setOpen] = useState(false)

  return (
    <Dialog open={open} onOpenChange={setOpen}>
      <DialogTrigger render={<Button size="lg" className="px-4" />}>
        Add app
      </DialogTrigger>
      <DialogContent className="p-5">
        <DialogHeader>
          <DialogTitle className="text-lg font-bold">Add app</DialogTitle>
          <DialogDescription>
            This saves the app&apos;s settings. It won&apos;t start a container
            yet.
          </DialogDescription>
        </DialogHeader>
        <ActionForm
          action={addApp}
          submitLabel="Add app"
          onSuccess={() => setOpen(false)}
        >
          <Field
            label="Name"
            name="name"
            required
            maxLength={40}
            autoComplete="off"
            autoCapitalize="none"
            hint="Lowercase letters, numbers and hyphens"
          />
          <Field
            label="Docker image"
            name="image"
            required
            maxLength={255}
            autoComplete="off"
            autoCapitalize="none"
            placeholder="nginx:latest"
          />
          <Field
            label="Port the app listens on"
            name="port"
            type="number"
            min={1}
            max={65535}
            required
            placeholder="80"
            className="w-28"
          />
        </ActionForm>
      </DialogContent>
    </Dialog>
  )
}
