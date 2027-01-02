import { getTranslate, title } from "@/lib/tolgee-server"
import { Suspense } from "react"

import { addDomain, removeDomain } from "@/app/actions"
import { ActionForm, Field } from "@/components/action-form"
import { LoadError } from "@/components/load-error"
import { RemoveButton } from "@/components/remove-button"
import type { Domain } from "@/lib/api"
import { authedApi } from "@/lib/session"

export const generateMetadata = title("Domains")

type Overview = { domains: Domain[]; own_address: string | null }

export default async function DomainsPage() {
  const t = await getTranslate()

  return (
    <>
      <h1 className="wordmark mb-3 text-4xl">{t("Domains")}</h1>
      <p className="mb-8 max-w-xl text-muted-foreground">
        {t(
          "Add your domain, and every new game server gets a name on it, such as smp.example.com. The panel makes the DNS records and keeps them right when a server moves or gets another port. The domain has to use Cloudflare for its DNS, which is free."
        )}
      </p>
      <Suspense
        fallback={
          <p className="text-muted-foreground">{t("Loading domains…")}</p>
        }
      >
        <Domains />
      </Suspense>
    </>
  )
}

async function Domains() {
  const t = await getTranslate()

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
                  {t(
                    "{services, plural, one {# game server} other {# game servers}}, this server is {server_ip}",
                    { services, server_ip }
                  )}
                  {domains.length > 1 &&
                    index === 0 &&
                    t(", used for new servers")}
                </p>
              </div>
              <RemoveButton
                name={domain}
                action={removeDomain.bind(null, id)}
                label={t("Remove domain")}
                description={t(
                  "Its game servers lose their names, and players need the IP address and port again. The panel also deletes the DNS records it made. If the token no longer works, delete those at Cloudflare yourself."
                )}
              />
            </li>
          ))}
        </ul>
      )}
      <h2 className="mb-5 text-xl font-bold">
        {domains.length > 0 ? t("Add or change a domain") : t("Add a domain")}
      </h2>
      <ActionForm
        action={addDomain}
        submitLabel={t("Test and add")}
        savedMessage={t("It works, and was saved")}
        className="max-w-md"
      >
        <Field
          label={t("Domain")}
          name="domain"
          required
          maxLength={253}
          inputMode="url"
          autoComplete="off"
          autoCapitalize="none"
          spellCheck={false}
          placeholder="example.com"
          hint={t(
            "Use play.example.com for names such as smp.play.example.com."
          )}
        />
        <Field
          label={t("Cloudflare API token")}
          name="token_password"
          type="password"
          required
          maxLength={500}
          autoComplete="off"
          hint={t(
            "At Cloudflare, open your profile, then API Tokens, and create one with the template Edit zone DNS for only this domain."
          )}
        />
        <Field
          label={t("IP address of this server")}
          name="server_ip"
          required
          maxLength={45}
          autoComplete="off"
          placeholder="203.0.113.10"
          defaultValue={domains[0]?.server_ip ?? own_address ?? undefined}
          hint={t(
            "Where players connect to. Other nodes use their own address."
          )}
        />
        <label className="flex items-start gap-2.5 text-sm">
          <input
            type="checkbox"
            name="for_existing"
            defaultChecked
            className="mt-0.5 size-4 accent-primary"
          />
          {t("Also give a name to game servers that don't have one yet")}
        </label>
      </ActionForm>
    </>
  )
}
