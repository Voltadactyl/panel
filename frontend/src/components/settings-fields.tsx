import { Choice, Field, SelectField, TextField } from "@/components/action-form"
import type { Game } from "@/lib/api"

/** How much of its node a service may use. */
export function LimitFields({
  memory,
  cpus,
}: {
  memory?: number | null
  cpus?: number | null
}) {
  return (
    <div className="grid gap-5 sm:grid-cols-2">
      <Field
        label="Memory limit in MB"
        name="memory_mb"
        type="number"
        min={64}
        placeholder="No limit"
        defaultValue={memory ? String(memory) : undefined}
        hint="1024 MB is 1 GB. A service that needs more is stopped and started again."
      />
      <Field
        label="CPU limit in cores"
        name="cpus"
        type="number"
        min={0.1}
        step={0.1}
        placeholder="No limit"
        defaultValue={cpus ? String(cpus) : undefined}
        hint="0.5 is half a core. A service that needs more gets slower."
      />
    </div>
  )
}

export function VariablesField({ defaultValue }: { defaultValue?: string }) {
  return (
    <TextField
      label="Environment variables"
      name="variables"
      rows={4}
      placeholder="NAME=value"
      defaultValue={defaultValue}
      hint="Optional, one per line"
    />
  )
}

/** What there is to choose about a game. */
export function GameFields({
  settings,
  values,
}: {
  settings: Game["settings"]
  values?: Record<string, string>
}) {
  return settings.map(({ name, label, kind, hint, ...setting }) => {
    const props = {
      label,
      name: `setting.${name}`,
      defaultValue: values?.[name] ?? setting.default,
      hint: hint ?? undefined,
    }
    if (typeof kind === "object") {
      return (
        <SelectField key={name} {...props}>
          {kind.choice.map(([value, label]) => (
            <option key={value} value={value}>
              {label}
            </option>
          ))}
        </SelectField>
      )
    }
    return (
      <Field
        key={name}
        {...props}
        required
        autoComplete="off"
        {...(kind === "number"
          ? { type: "number", min: 1, max: 1000 }
          : { maxLength: 60 })}
      />
    )
  })
}

export function EulaField({ url }: { url: string }) {
  return (
    <Choice
      type="checkbox"
      name="accept_eula"
      value="on"
      required
      label="I accept the license agreement"
      hint={
        <a
          href={url}
          target="_blank"
          rel="noreferrer"
          className="underline underline-offset-4"
        >
          {url.replace("https://", "")}
        </a>
      }
    />
  )
}
