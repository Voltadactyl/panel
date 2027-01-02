import { getTranslate, title } from "@/lib/tolgee-server"
import { notFound } from "next/navigation"

import { ApiKeys } from "@/components/api-keys"
import { Copyable } from "@/components/copyable"
import { LoadError } from "@/components/load-error"
import { ScrollToHash } from "@/components/scroll-to-hash"
import { Section } from "@/components/section"
import type { ApiKey } from "@/lib/api"
import { authedApi, getOwnSession, panelUrl } from "@/lib/session"

export const generateMetadata = title("API keys")

export default async function Page() {
  const t = await getTranslate()

  const session = await getOwnSession()
  if (!session.ok) return <LoadError message={session.error} />
  if (!session.data.user.is_admin) notFound()
  const keys = await authedApi<ApiKey[]>("/keys")
  if (!keys.ok) return <LoadError message={keys.error} />

  return (
    <>
      <Section
        id="api-keys"
        title={t("API keys")}
        description={t(
          "Let other programs, such as a billing system, manage services and nodes. They can't change accounts or panel settings."
        )}
      >
        <ApiKeys keys={keys.data} />
        <div id="assistants" className="mt-10 scroll-mt-6">
          <h3 className="font-semibold">{t("AI assistants")}</h3>
          <p className="mt-1 mb-3 text-sm text-muted-foreground">
            {t(
              "An assistant that supports MCP can manage services with this address and an API key as its bearer token."
            )}
          </p>
          <dl className="border-t">
            <Copyable
              label={t("MCP address")}
              value={`${await panelUrl()}/api/mcp`}
              secret={false}
            />
          </dl>
        </div>
      </Section>
      <ScrollToHash />
    </>
  )
}
