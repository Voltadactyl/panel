"use client"

import { useState } from "react"

import { addApiKey, removeApiKey } from "@/app/actions"
import { ActionForm, Choice, Field } from "@/components/action-form"
import { Copyable } from "@/components/copyable"
import { RemoveButton } from "@/components/remove-button"
import type { ApiKey } from "@/lib/api"
import { formatDate } from "@/lib/format"

/** An admin's own API keys, and a form to add one. */
export function ApiKeys({ keys }: { keys: ApiKey[] }) {
  const [created, setCreated] = useState<string>()

  return (
    <>
      {keys.length > 0 && (
        <ul className="mb-8 border-t">
          {keys.map(({ id, name, read_only, last_used_at }) => (
            <li
              key={id}
              className="flex items-center justify-between gap-4 border-b py-3"
            >
              <span className="min-w-0">
                <span className="font-semibold break-words">{name}</span>
                <span className="block text-sm text-muted-foreground">
                  {read_only ? "Read only" : "Can make changes"},{" "}
                  {last_used_at
                    ? `last used ${formatDate(last_used_at)}`
                    : "never used"}
                </span>
              </span>
              <RemoveButton
                name={name}
                action={removeApiKey.bind(null, id)}
                label="Remove API key"
                description="Programs that use this key lose access right away."
              />
            </li>
          ))}
        </ul>
      )}
      {created && (
        <div className="mb-8 bg-muted p-5" role="status">
          <p className="mb-3 font-medium">
            Copy your new key now. It won&apos;t be shown again.
          </p>
          <dl>
            <Copyable label="API key" value={created} secret={false} />
          </dl>
        </div>
      )}
      <ActionForm
        action={async (form) => {
          const result = await addApiKey(form)
          setCreated(result.key)
          return result
        }}
        submitLabel="Add API key"
      >
        <Field
          label="Name"
          name="name"
          required
          maxLength={60}
          autoComplete="off"
          placeholder="Billing"
          hint="What you'll use it for"
        />
        <Choice
          type="checkbox"
          name="read_only"
          value="on"
          label="Read only"
          hint="It can see services with their passwords, but change nothing."
        />
      </ActionForm>
    </>
  )
}
