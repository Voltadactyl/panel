"use client"

import { useTranslate } from "@tolgee/react"
import { useEffect, useEffectEvent, useState } from "react"

import { checkAddress } from "@/app/actions"
import { Field, SelectField } from "@/components/action-form"
import { Copyable } from "@/components/copyable"
import type { Address, Domain } from "@/lib/api"

/** Chooses the name that players join a game server with. */
export function AddressFields({
  address,
  suggestion,
  domains,
}: {
  address: string | null
  suggestion: string
  domains: Domain[]
}) {
  const { t } = useTranslate()

  const domain = domains
    .map(({ domain }) => domain)
    .filter((domain) => address?.endsWith(`.${domain}`))
    .sort((a, b) => b.length - a.length)[0]
  const [place, setPlace] = useState(domain ?? (address ? "own" : ""))

  return (
    <>
      <SelectField
        label={t("Domain")}
        name="place"
        defaultValue={place}
        onChange={setPlace}
        hint={
          domains.length === 0
            ? t(
                "Under Admin, Domains, you can add one that names every game server by itself."
              )
            : undefined
        }
      >
        <option value="">{t("None, only the IP address and port")}</option>
        {domains.map(({ id, domain }) => (
          <option key={id}>{domain}</option>
        ))}
        <option value="own">{t("Another domain")}</option>
      </SelectField>
      {place === "own" ? (
        <Field
          label={t("Address")}
          name="own"
          required
          maxLength={253}
          inputMode="url"
          autoComplete="off"
          autoCapitalize="none"
          spellCheck={false}
          placeholder="play.example.com"
          defaultValue={address && !domain ? address : undefined}
          hint={t(
            "A domain from any provider. After saving, the panel shows which DNS records to add there."
          )}
        />
      ) : (
        place && (
          <Field
            key={place}
            label={t("Name")}
            name="name"
            required
            maxLength={63}
            autoComplete="off"
            autoCapitalize="none"
            spellCheck={false}
            defaultValue={
              domain ? address?.slice(0, -domain.length - 1) : suggestion
            }
            hint={t("Goes in front of .{place}", { place })}
          />
        )
      )}
    </>
  )
}

/** Whether a game server's name works, and the DNS records to add if the panel can't. */
export function AddressStatus({ id }: { id: number }) {
  const { t } = useTranslate()

  const [address, setAddress] = useState<Address | null>()
  const [error, setError] = useState<string>()
  const failed = useEffectEvent(() => t("Couldn't check the address."))

  useEffect(() => {
    let timer: ReturnType<typeof setTimeout>
    let cancelled = false
    async function look() {
      const result = await checkAddress(id).catch(() => ({
        ok: false as const,
        error: failed(),
      }))
      if (cancelled) return
      if (result.ok) setAddress(result.data)
      setError(result.ok ? undefined : result.error)
      const isReady = result.ok && result.data?.is_ready
      const isQuick = result.ok && result.data?.is_automatic
      if (!isReady) timer = setTimeout(look, isQuick ? 3000 : 15000)
    }
    look()
    return () => {
      cancelled = true
      clearTimeout(timer)
    }
  }, [id])

  if (error || address?.problem) {
    return (
      <p
        role="alert"
        className="mt-6 border-l-4 border-destructive bg-muted p-4 break-words"
      >
        {error ?? address?.problem}
      </p>
    )
  }
  if (!address) return null
  if (address.is_automatic) {
    return (
      <p role="status" className="mt-6 max-w-xl text-muted-foreground">
        {address.is_ready
          ? t(
              "The DNS records are in place. A new name can take a few minutes to work everywhere."
            )
          : t("Making the DNS records…")}
      </p>
    )
  }

  return (
    <div className="mt-8">
      <h3 className="font-semibold">{t("DNS records for this address")}</h3>
      <p role="status" className="mt-1 mb-4 max-w-xl text-muted-foreground">
        {address.is_ready
          ? t("They all work, so players can join with this address.")
          : t(
              "Add these where the domain is managed. It can take a while before changes there are seen here. At Cloudflare, turn the proxy off for them."
            )}
      </p>
      <div className="grid gap-6">
        {address.records.map((record) => (
          <DnsRecord key={record.type} record={record} />
        ))}
      </div>
    </div>
  )
}

function DnsRecord({ record }: { record: Address["records"][number] }) {
  const { t } = useTranslate()

  const { type, name, value, is_right, found } = record
  const [priority, weight, port, target] = value.split(" ")

  return (
    <section aria-label={`${type} record`}>
      <p className="flex flex-wrap items-baseline gap-x-3">
        <span className="font-semibold">{t("{type} record", { type })}</span>
        <span className="flex items-center gap-2 text-sm">
          <span
            aria-hidden
            className={
              is_right
                ? "size-2 rounded-full bg-[#2f7d4f] dark:bg-[#6cc08b]"
                : "size-2 rounded-full bg-muted-foreground"
            }
          />
          {is_right
            ? t("Works")
            : found
              ? t("Leads somewhere else")
              : t("Not found yet")}
        </span>
      </p>
      {found && (
        <p className="mt-1 text-sm break-all text-muted-foreground">
          {t("Now it says {found}", { found })}
        </p>
      )}
      <dl className="mt-2 border-t">
        <Copyable label={t("Name")} value={name} secret={false} />
        {type === "SRV" ? (
          <>
            <Copyable label={t("Priority")} value={priority} secret={false} />
            <Copyable label={t("Weight")} value={weight} secret={false} />
            <Copyable label={t("Port")} value={port} secret={false} />
            <Copyable label={t("Target")} value={target} secret={false} />
          </>
        ) : (
          <Copyable
            label={type === "CNAME" ? t("Target") : t("IP address")}
            value={value}
            secret={false}
          />
        )}
      </dl>
    </section>
  )
}
