"use client"

import { useTranslate } from "@tolgee/react"
import { useEffect, useState } from "react"

import { loadProperties, saveProperties } from "@/app/actions"
import {
  ActionForm,
  Choice,
  Field,
  SelectField,
  TextField,
} from "@/components/action-form"
import { Button } from "@/components/ui/button"
import type { Property, Result } from "@/lib/api"

/** What people can change in a Minecraft server's server.properties. */
export function Properties({
  id,
  canRestart,
}: {
  id: number
  canRestart: boolean
}) {
  const { t } = useTranslate()

  const [loaded, setLoaded] = useState<Result<Property[]>>()
  // Loaded here and not by the page, which reloads all the time.
  useEffect(() => {
    let isOpen = true
    loadProperties(id).then((result) => isOpen && setLoaded(result))
    return () => {
      isOpen = false
    }
  }, [id])

  return (
    <section>
      <h2 className="text-xl font-bold">{t("Minecraft settings")}</h2>
      <p className="mt-1 mb-6 max-w-xl text-muted-foreground">
        {t(
          "These are in the file server.properties. The server uses changes once it restarts."
        )}
      </p>
      {!loaded && <p className="text-muted-foreground">{t("Loading…")}</p>}
      {loaded && !loaded.ok && (
        <>
          <p role="alert" className="mb-4 max-w-xl">
            {loaded.error}
          </p>
          <Button
            variant="outline"
            onClick={async () => {
              setLoaded(undefined)
              setLoaded(await loadProperties(id))
            }}
          >
            {t("Try again")}
          </Button>
        </>
      )}
      {loaded?.ok && (
        <PropertiesForm
          id={id}
          canRestart={canRestart}
          properties={loaded.data}
          onSave={async () => setLoaded(await loadProperties(id))}
        />
      )}
    </section>
  )
}

function PropertiesForm({
  id,
  canRestart,
  properties,
  onSave,
}: {
  id: number
  canRestart: boolean
  properties: Property[]
  onSave: () => Promise<void>
}) {
  const { t } = useTranslate()

  const known = properties.filter(({ label }) => label)
  const other = properties.filter(({ label }) => !label)

  return (
    <ActionForm
      action={async (form) => {
        const state = await saveProperties(id, form)
        // Forms go back to what they started with, so that has to be the new values.
        if (state.saved) await onSave()
        return state
      }}
      submitLabel={t("Save Minecraft settings")}
      savedMessage={t("Saved")}
      className="gap-8"
    >
      <Fields properties={known} />
      {other.length > 0 && (
        <details>
          <summary className="cursor-pointer font-medium">
            {t("{length} more settings", { length: other.length })}
          </summary>
          <p className="mt-2 mb-6 max-w-xl text-sm text-muted-foreground">
            {t(
              "The panel doesn't know these, so they have the names from the file. The Minecraft Wiki explains what they do."
            )}
          </p>
          <Fields properties={other} />
        </details>
      )}
      {canRestart && (
        <Choice
          type="checkbox"
          name="restart"
          value="on"
          defaultChecked
          label={t("Restart the server now")}
          hint={t("Players are disconnected for a moment.")}
        />
      )}
    </ActionForm>
  )
}

function Fields({ properties }: { properties: Property[] }) {
  const switches = properties.filter(({ kind }) => kind === "switch")
  const others = properties.filter(({ kind }) => kind !== "switch")

  return (
    <div className="grid gap-8">
      <div className="grid gap-x-8 gap-y-5 sm:grid-cols-2">
        {others.map((property) => (
          <PropertyField key={property.name} {...property} />
        ))}
      </div>
      <div className="grid gap-x-8 gap-y-3 sm:grid-cols-2">
        {switches.map(({ name, label, hint, value }) => (
          <div key={name}>
            {/* Browsers leave out what isn't checked, so this says that it's off. */}
            <input type="hidden" name={name} value="false" />
            <Choice
              type="checkbox"
              name={name}
              value="true"
              defaultChecked={value === "true"}
              label={label ?? name}
              hint={hint}
            />
          </div>
        ))}
      </div>
    </div>
  )
}

function PropertyField({ name, label, hint, kind, value }: Property) {
  const props = {
    name,
    label: label ?? name,
    hint: hint ?? undefined,
    defaultValue: value,
  }
  if (typeof kind === "object" && "choice" in kind) {
    return (
      <SelectField {...props}>
        {kind.choice.map(([value, label]) => (
          <option key={value} value={value}>
            {label}
          </option>
        ))}
      </SelectField>
    )
  }
  // A normal field would drop line breaks.
  if (name === "motd" || value.includes("\n")) {
    return <TextField {...props} rows={2} maxLength={2000} />
  }
  const isNumber = typeof kind === "object"
  return (
    <Field
      {...props}
      autoComplete="off"
      {...(isNumber
        ? {
            type: "number",
            required: true,
            min: kind.number[0],
            max: kind.number[1],
          }
        : { maxLength: 2000 })}
    />
  )
}
