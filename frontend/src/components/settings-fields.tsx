import { Choice, Field, SelectField, TextField } from "@/components/action-form"
import type { Game, Source } from "@/lib/api"
import { formatBytes } from "@/lib/format"

/** How much of its node a service may use. */
export function LimitFields({
  memory,
  needsMemory = false,
  cpus,
  disk,
  diskUsed,
}: {
  memory?: number | null
  /** Games from eggs don't start without it. */
  needsMemory?: boolean
  cpus?: number | null
  disk?: number | null
  /** In bytes. */
  diskUsed?: number | null
}) {
  return (
    <div className="grid gap-5 sm:grid-cols-2">
      <Field
        label="Memory limit in MB"
        name="memory_mb"
        type="number"
        min={64}
        required={needsMemory}
        placeholder={needsMemory ? undefined : "No limit"}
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
      <Field
        label="Disk limit in MB"
        name="disk_mb"
        type="number"
        min={64}
        placeholder="No limit"
        defaultValue={disk ? String(disk) : undefined}
        hint={`${diskUsed ? `Uses ${formatBytes(diskUsed)} now. ` : ""}The panel checks this every minute and stops a service that uses more.`}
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
  return settings.map(({ name, label, kind, hint, optional, ...setting }) => {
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
        required={!optional}
        autoComplete="off"
        {...(kind === "number"
          ? { type: "number", min: 1, max: 1000 }
          : { maxLength: { names: 500, line: 4000, text: 60 }[kind] })}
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

/** Which code to build. */
export function SourceFields({ source }: { source?: Source }) {
  return (
    <>
      <Field
        label="GitHub repository"
        name="repo"
        required
        maxLength={200}
        autoComplete="off"
        autoCapitalize="none"
        spellCheck={false}
        placeholder="owner/name"
        defaultValue={source?.repo}
      />
      <div className="grid gap-5 sm:grid-cols-2">
        <Field
          label="Branch"
          name="branch"
          maxLength={200}
          autoComplete="off"
          autoCapitalize="none"
          spellCheck={false}
          placeholder="The default branch"
          defaultValue={source?.branch}
        />
        <Field
          label="Dockerfile"
          name="dockerfile"
          maxLength={200}
          autoComplete="off"
          autoCapitalize="none"
          spellCheck={false}
          defaultValue={source?.dockerfile ?? "Dockerfile"}
          hint="Where it is in the repository"
        />
      </div>
      <Field
        label="Access token"
        name="token_password"
        type="password"
        maxLength={500}
        autoComplete="off"
        placeholder={source?.has_token ? "Saved" : undefined}
        hint="Only for private repositories. Make a fine-grained token on GitHub that can read this repository's contents."
      />
      <Choice
        type="checkbox"
        name="auto_deploy"
        value="on"
        defaultChecked={source?.auto_deploy ?? true}
        label="Deploy every push"
        hint="The panel looks for new commits every minute."
      />
    </>
  )
}
