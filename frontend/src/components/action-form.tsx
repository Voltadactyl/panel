"use client"

import { useTranslate } from "@tolgee/react"
import { createContext, useActionState, useContext, useId } from "react"

import type { FormState } from "@/app/actions"
import { Button } from "@/components/ui/button"
import { Input } from "@/components/ui/input"
import { Label } from "@/components/ui/label"
import { cn } from "@/lib/utils"

/** What was typed before a failed submit, because React clears forms afterwards. */
const FormValues = createContext<Record<string, string> | undefined>(undefined)

/** A form that runs a server action and shows its error or a success message. */
export function ActionForm({
  action,
  submitLabel,
  savedMessage,
  onSuccess,
  onCancel,
  className,
  children,
}: {
  action: (form: FormData) => Promise<FormState>
  submitLabel: string
  savedMessage?: string
  onSuccess?: () => void
  /** Adds a button that leaves the form without saving. */
  onCancel?: () => void
  className?: string
  children: React.ReactNode
}) {
  const { t } = useTranslate()

  const [state, submit, pending] = useActionState(
    async (_: FormState, form: FormData) => {
      const next = await action(form)
      if (!next.error) onSuccess?.()
      return next
    },
    {}
  )

  return (
    <form action={submit} className={cn("grid gap-5", className)}>
      <FormValues value={state.values}>{children}</FormValues>
      {state.error && (
        <p role="alert" className="text-sm text-destructive">
          {state.error}
        </p>
      )}
      <div className="flex items-center gap-4">
        <Button type="submit" size="lg" className="px-4" disabled={pending}>
          {submitLabel}
        </Button>
        {onCancel && (
          <Button type="button" variant="outline" size="lg" onClick={onCancel}>
            {t("Cancel")}
          </Button>
        )}
        <p role="status" className="text-sm text-muted-foreground">
          {state.saved && !pending && savedMessage}
        </p>
      </div>
    </form>
  )
}

export function Field({
  label,
  name,
  hint,
  defaultValue,
  ...props
}: React.ComponentProps<typeof Input> & {
  label: string
  name: string
  hint?: string
  defaultValue?: string
}) {
  // Next.js keeps earlier pages in the document, so fixed ids could clash.
  const id = useId()
  const values = useContext(FormValues)

  return (
    <div className="grid content-start gap-2">
      <Label htmlFor={id}>{label}</Label>
      <Input
        id={id}
        name={name}
        aria-describedby={hint ? `${id}-hint` : undefined}
        defaultValue={values?.[name] ?? defaultValue}
        {...props}
      />
      {hint && (
        <p id={`${id}-hint`} className="text-xs text-muted-foreground">
          {hint}
        </p>
      )}
    </div>
  )
}

/** Like {@link Field}, for several lines of text. */
export function TextField({
  label,
  name,
  hint,
  defaultValue,
  ...props
}: React.ComponentProps<"textarea"> & {
  label: string
  name: string
  hint?: string
  defaultValue?: string
}) {
  const id = useId()
  const values = useContext(FormValues)

  return (
    <div className="grid content-start gap-2">
      <Label htmlFor={id}>{label}</Label>
      <textarea
        id={id}
        name={name}
        aria-describedby={hint ? `${id}-hint` : undefined}
        defaultValue={values?.[name] ?? defaultValue}
        autoCapitalize="none"
        autoComplete="off"
        spellCheck={false}
        className="w-full rounded-lg border border-input bg-transparent px-2.5 py-1.5 text-base outline-none placeholder:text-muted-foreground focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/50 md:text-sm"
        {...props}
      />
      {hint && (
        <p id={`${id}-hint`} className="text-xs text-muted-foreground">
          {hint}
        </p>
      )}
    </div>
  )
}

/** Like {@link Field}, to pick one of a few options. */
export function SelectField({
  label,
  name,
  defaultValue,
  hint,
  onChange,
  children,
}: {
  label: string
  name: string
  defaultValue?: string
  hint?: React.ReactNode
  onChange?: (value: string) => void
  children: React.ReactNode
}) {
  const id = useId()
  const values = useContext(FormValues)
  const initial = values?.[name] ?? defaultValue

  return (
    <div className="grid content-start gap-2">
      <Label htmlFor={id}>{label}</Label>
      <select
        // React only applies a select's default once, so start over after an error.
        key={initial}
        id={id}
        name={name}
        defaultValue={initial}
        aria-describedby={hint ? `${id}-hint` : undefined}
        onChange={(event) => onChange?.(event.target.value)}
        className="h-8 w-full rounded-lg border border-input bg-background px-2 text-base outline-none focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/50 md:text-sm"
      >
        {children}
      </select>
      {hint && (
        <p id={`${id}-hint`} className="text-xs text-muted-foreground">
          {hint}
        </p>
      )}
    </div>
  )
}

/** A checkbox or radio button with an explanation. */
export function Choice({
  type,
  name,
  value,
  label,
  hint,
  defaultChecked,
  required,
}: {
  type: "checkbox" | "radio"
  name: string
  value: string
  label: string
  hint: React.ReactNode
  defaultChecked?: boolean
  required?: boolean
}) {
  const values = useContext(FormValues)

  return (
    <label className="flex items-start gap-2.5 text-sm">
      <input
        type={type}
        name={name}
        value={value}
        required={required}
        defaultChecked={
          // Several with the same name are separated by commas.
          values ? !!values[name]?.split(",").includes(value) : defaultChecked
        }
        className="mt-0.5 size-4 shrink-0 accent-primary"
      />
      <span>
        <span className="font-medium">{label}</span>
        <span className="block text-muted-foreground">{hint}</span>
      </span>
    </label>
  )
}
