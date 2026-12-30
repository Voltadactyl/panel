import type { Metadata } from "next"
import { Suspense } from "react"

import { addDomain, removeDomain } from "@/app/actions"
import { ActionForm, Field } from "@/components/action-form"
import { LoadError } from "@/components/load-error"
import { RemoveButton } from "@/components/remove-button"
import type { Domain } from "@/lib/api"
import { authedApi } from "@/lib/session"

export const metadata: Metadata = { title: "Domains" }

type Overview = { domains: Domain[]; own_address: string | null }

export default function DomainsPage() {
  return (
    <>
      <h1 className="wordmark mb-3 text-4xl">Domains</h1>
      <p className="mb-8 max-w-xl text-muted-foreground">
        Add your domain, and every new game server gets a name on it, such as
        smp.example.com. The panel makes the DNS records and keeps them right
        when a server moves or gets another port. The domain has to use
        Cloudflare for its DNS, which is free.
      </p>
      <Suspense
        fallback={<p className="text-muted-foreground">Loading domains…</p>}
      >
        <Domains />
      </Suspense>
    </>
  )
}

async function Domains() {
  const result = await authedApi<Overview>("/domains")
  if (!result.ok) return <LoadError message={result.error} />
  const { domains, own_address } = result.data

  return (
    <>
      {domains.length > 0 && (
        <ul className="mb-12 border-t">
          {domains.map(({ id, domain, server_ip, services }, index) => (
            <li
              key={id}
              className="flex items-center justify-between gap-4 border-b py-3"
            >
              <div className="min-w-0">
                <p className="font-semibold break-all">{domain}</p>
                <p className="text-sm break-all text-muted-foreground">
                  {services} {services === 1 ? "game server" : "game servers"},
                  this server is {server_ip}
                  {domains.length > 1 &&
                    index === 0 &&
                    ", used for new servers"}
                </p>
              </div>
              <RemoveButton
                name={domain}
                action={removeDomain.bind(null, id)}
                label="Remove domain"
                description="Its game servers lose their names, and players need the IP address and port again. The panel also deletes the DNS records it made. If the token no longer works, delete those at Cloudflare yourself."
              />
            </li>
          ))}
        </ul>
      )}
      <h2 className="mb-5 text-xl font-bold">
        {domains.length > 0 ? "Add or change a domain" : "Add a domain"}
      </h2>
      <ActionForm
        action={addDomain}
        submitLabel="Test and add"
        savedMessage="It works, and was saved"
        className="max-w-md"
      >
        <Field
          label="Domain"
          name="domain"
          required
          maxLength={253}
          inputMode="url"
          autoComplete="off"
          autoCapitalize="none"
          spellCheck={false}
          placeholder="example.com"
          hint="Use play.example.com for names such as smp.play.example.com."
        />
        <Field
          label="Cloudflare API token"
          name="token_password"
          type="password"
          required
          maxLength={500}
          autoComplete="off"
          hint="At Cloudflare, open your profile, then API Tokens, and create one with the template Edit zone DNS for only this domain."
        />
        <Field
          label="IP address of this server"
          name="server_ip"
          required
          maxLength={45}
          autoComplete="off"
          placeholder="203.0.113.10"
          defaultValue={domains[0]?.server_ip ?? own_address ?? undefined}
          hint="Where players connect to. Other nodes use their own address."
        />
        <label className="flex items-start gap-2.5 text-sm">
          <input
            type="checkbox"
            name="for_existing"
            defaultChecked
            className="mt-0.5 size-4 accent-primary"
          />
          Also give a name to game servers that don&apos;t have one yet
        </label>
      </ActionForm>
    </>
  )
}
