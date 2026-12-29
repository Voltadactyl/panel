import { Field } from "@/components/action-form"

/** How a service is reached from outside. */
export function AccessFields({
  withDomain,
  domain,
  publicPort,
  suggestedPort,
}: {
  withDomain: boolean
  domain?: string | null
  publicPort?: number | null
  suggestedPort: number
}) {
  return (
    <>
      {withDomain && (
        <Field
          label="Domain (optional)"
          name="domain"
          inputMode="url"
          autoComplete="off"
          autoCapitalize="none"
          spellCheck={false}
          placeholder="app.example.com"
          defaultValue={domain ?? undefined}
          hint="Opens the service over HTTPS. First point the domain to the server it runs on, with an A record at your DNS provider."
        />
      )}
      <Field
        label="Public port (optional)"
        name="public_port"
        type="number"
        min={1}
        max={65535}
        className="w-32"
        placeholder={String(suggestedPort)}
        defaultValue={publicPort ? String(publicPort) : undefined}
        hint={
          withDomain
            ? "Also opens this port on the server to the whole internet, without HTTPS. You don't need it if you use a domain."
            : "Opens this port on the server to the whole internet, unencrypted. Leave it empty to keep the service private."
        }
      />
    </>
  )
}
