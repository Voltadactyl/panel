import { Choice, Field } from "@/components/action-form"
import type { PanelSettings } from "@/lib/api"

export function SmtpFields({ smtp }: Pick<PanelSettings, "smtp">) {
  const security = smtp?.security ?? "starttls"

  return (
    <>
      <div className="grid gap-5 sm:grid-cols-[1fr_7rem]">
        <Field
          label="Server"
          name="host"
          required
          maxLength={253}
          autoCapitalize="none"
          spellCheck={false}
          placeholder="smtp.example.com"
          defaultValue={smtp?.host}
        />
        <Field
          label="Port"
          name="port"
          type="number"
          min={1}
          max={65535}
          required
          defaultValue={String(smtp?.port ?? 587)}
        />
      </div>
      <fieldset className="grid gap-3">
        <legend className="mb-3 text-sm font-medium">Encryption</legend>
        <Choice
          type="radio"
          name="security"
          value="starttls"
          label="STARTTLS"
          hint="Usually port 587"
          defaultChecked={security === "starttls"}
        />
        <Choice
          type="radio"
          name="security"
          value="tls"
          label="TLS"
          hint="Usually port 465"
          defaultChecked={security === "tls"}
        />
        <Choice
          type="radio"
          name="security"
          value="none"
          label="None"
          hint="Only for a mail server on the same machine or network"
          defaultChecked={security === "none"}
        />
      </fieldset>
      <Field
        label="Mail server username"
        name="username"
        autoComplete="off"
        autoCapitalize="none"
        spellCheck={false}
        defaultValue={smtp?.username}
        hint="Leave empty if the server doesn't need a login"
      />
      <Field
        label="Mail server password"
        name="password"
        type="password"
        autoComplete="off"
        hint={
          smtp?.has_password
            ? "Leave empty to keep the saved password"
            : undefined
        }
      />
      <Field
        label="Send from"
        name="from"
        type="email"
        required
        maxLength={254}
        placeholder="panel@example.com"
        defaultValue={smtp?.from}
      />
    </>
  )
}
