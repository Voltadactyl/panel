import { getTranslate } from "@/lib/tolgee-server"
import { Choice, Field, SelectField, TextField } from "@/components/action-form"
import type { Game, Source, Stack } from "@/lib/api"
import { formatBytes } from "@/lib/format"

/** How much of its node a service may use. */
export async function LimitFields({
  memory,
  needsMemory = false,
  cpus,
  disk,
  diskUsed,
  onlyDisk = false,
}: {
  memory?: number | null
  /** Games from eggs don't start without it. */
  needsMemory?: boolean
  cpus?: number | null
  disk?: number | null
  /** In bytes. */
  diskUsed?: number | null
  /** A Compose file has the other limits itself. */
  onlyDisk?: boolean
}) {
  const t = await getTranslate()

  return (
    <div className="grid gap-5 sm:grid-cols-2">
      {!onlyDisk && (
        <>
          <Field
            label={t("Memory limit in MB")}
            name="memory_mb"
            type="number"
            min={64}
            required={needsMemory}
            placeholder={needsMemory ? undefined : t("No limit")}
            defaultValue={memory ? String(memory) : undefined}
            hint={t(
              "1024 MB is 1 GB. A service that needs more is stopped and started again."
            )}
          />
          <Field
            label={t("CPU limit in cores")}
            name="cpus"
            type="number"
            min={0.1}
            step={0.1}
            placeholder={t("No limit")}
            defaultValue={cpus ? String(cpus) : undefined}
            hint={t(
              "0.5 is half a core. A service that needs more gets slower."
            )}
          />
        </>
      )}
      <Field
        label={t("Disk limit in MB")}
        name="disk_mb"
        type="number"
        min={64}
        placeholder={t("No limit")}
        defaultValue={disk ? String(disk) : undefined}
        hint={`${diskUsed ? `${t("Uses {size} now.", { size: formatBytes(diskUsed) })} ` : ""}${t("The panel checks this every minute and stops a service that uses more.")}`}
      />
    </div>
  )
}

export async function VariablesField({
  defaultValue,
}: {
  defaultValue?: string
}) {
  const t = await getTranslate()

  return (
    <TextField
      label={t("Environment variables")}
      name="variables"
      rows={4}
      placeholder="NAME=value"
      defaultValue={defaultValue}
      hint={t("Optional, one per line")}
    />
  )
}

/** The containers to run together. */
export async function ComposeFields({
  stack,
}: {
  stack?: Stack & { port: number }
}) {
  const t = await getTranslate()

  return (
    <>
      <TextField
        label={t("Compose file")}
        name="compose"
        required
        rows={16}
        maxLength={200000}
        className="w-full rounded-lg border border-input bg-transparent px-2.5 py-2 font-mono text-base leading-relaxed whitespace-pre outline-none placeholder:text-muted-foreground focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/50 md:text-sm"
        placeholder={
          "services:\n  app:\n    image: ghost:5\n    ports: ['2368']\n  db:\n    image: mysql:8\n    volumes: ['./data:/var/lib/mysql']"
        }
        defaultValue={stack?.file ?? undefined}
        hint={t(
          "Every container needs an image. Folders such as ./data become volumes, which are part of backups."
        )}
      />
      <div className="grid gap-5 sm:grid-cols-2">
        <Field
          label={t("Main container")}
          name="main"
          maxLength={100}
          autoComplete="off"
          autoCapitalize="none"
          spellCheck={false}
          defaultValue={stack?.main}
          placeholder={t("The first with a port")}
          hint={t(
            "Gets the domain and public port. This is its name in the file."
          )}
        />
        <Field
          label={t("Port it listens on")}
          name="port"
          type="number"
          min={1}
          max={65535}
          defaultValue={stack && String(stack.port)}
          placeholder={t("From the file")}
        />
      </div>
    </>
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

export async function EulaField({ url }: { url: string }) {
  const t = await getTranslate()

  return (
    <Choice
      type="checkbox"
      name="accept_eula"
      value="on"
      required
      label={t("I accept the license agreement")}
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
export async function SourceFields({ source }: { source?: Source }) {
  const t = await getTranslate()

  return (
    <>
      <Field
        label={t("GitHub repository")}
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
          label={t("Branch")}
          name="branch"
          maxLength={200}
          autoComplete="off"
          autoCapitalize="none"
          spellCheck={false}
          placeholder={t("The default branch")}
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
          hint={t(
            "If there isn't one, the panel finds out how to run Node.js, Python, PHP, Ruby, Go, Rust and plain websites."
          )}
        />
      </div>
      <details open={!!(source?.build_command || source?.start_command)}>
        <summary className="cursor-pointer text-sm font-medium">
          {t("Commands without a Dockerfile")}
        </summary>
        <div className="mt-4 grid gap-5 sm:grid-cols-2">
          <Field
            label={t("Build command")}
            name="build_command"
            maxLength={1000}
            autoComplete="off"
            autoCapitalize="none"
            spellCheck={false}
            placeholder={t("Found by itself")}
            defaultValue={source?.build_command}
          />
          <Field
            label={t("Start command")}
            name="start_command"
            maxLength={1000}
            autoComplete="off"
            autoCapitalize="none"
            spellCheck={false}
            placeholder={t("Found by itself")}
            defaultValue={source?.start_command}
            hint={t("The app has to listen on $PORT.")}
          />
        </div>
      </details>
      <Field
        label={t("Access token")}
        name="token_password"
        type="password"
        maxLength={500}
        autoComplete="off"
        placeholder={source?.has_token ? t("Saved") : undefined}
        hint={t(
          "Only for private repositories. Make a fine-grained token on GitHub that can read this repository's contents."
        )}
      />
      <Choice
        type="checkbox"
        name="auto_deploy"
        value="on"
        defaultChecked={source?.auto_deploy ?? true}
        label={t("Deploy every push")}
        hint={t("The panel looks for new commits every minute.")}
      />
    </>
  )
}
