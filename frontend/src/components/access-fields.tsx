"use client"

import { useTranslate } from "@tolgee/react"
import Link from "next/link"
import { useState } from "react"

import { Field, SelectField } from "@/components/action-form"
import type { Allocation, Node } from "@/lib/api"

/** Where a service runs and how it's reached from outside. */
export function AccessFields({
  withDomain,
  withPort = true,
  isMove = false,
  isGame = false,
  domain,
  publicPort,
  extraPorts,
  allocations,
  ...placement
}: {
  withDomain: boolean
  withPort?: boolean
  /** Always shows the node, even if there is only one to move to. */
  isMove?: boolean
  /** Players need a port, so it can't be left out. */
  isGame?: boolean
  domain?: string | null
  publicPort?: number | null
  /** Only for games from eggs, which can need more than one. */
  extraPorts?: number[]
  allocations: Allocation[]
} & (
  | { /** The nodes to choose from. */ nodes: Node[] }
  | { /** The node it already runs on. */ node: number }
)) {
  const { t } = useTranslate()

  const nodes = "nodes" in placement ? placement.nodes : []
  const [chosen, setChosen] = useState(
    "node" in placement
      ? placement.node
      : placement.nodes.find((node) => node.online)?.id
  )
  const ports = allocations
    .filter(
      ({ node_id, port, service_id }) =>
        node_id === chosen && (service_id === null || port === publicPort)
    )
    .map(({ port }) => port)

  return (
    <>
      {nodes.length > (isMove ? 0 : 1) && (
        <SelectField
          label={t("Node")}
          name="node_id"
          defaultValue={String(chosen)}
          onChange={(id) => setChosen(Number(id))}
        >
          {nodes.map(({ id, name, online }) => (
            <option key={id} value={id} disabled={!online}>
              {online ? name : `${name} (offline)`}
            </option>
          ))}
        </SelectField>
      )}
      {withDomain && (
        <Field
          label={t("Domain (optional)")}
          name="domain"
          inputMode="url"
          autoComplete="off"
          autoCapitalize="none"
          spellCheck={false}
          placeholder="app.example.com"
          defaultValue={domain ?? undefined}
          hint={t(
            "Opens the service over HTTPS. First point the domain to the server it runs on, with an A record at your DNS provider."
          )}
        />
      )}
      {withPort && (
        <SelectField
          // Every node has its own ports, so start over when it changes.
          key={chosen}
          label={t("Public port")}
          name="public_port"
          defaultValue={publicPort ? String(publicPort) : ""}
          hint={
            <>
              {isGame
                ? t("Players connect to this port.")
                : withDomain
                  ? t(
                      "Also opens this port to the whole internet, without HTTPS. You don't need it if you use a domain."
                    )
                  : t(
                      "Opens this port to the whole internet, unencrypted."
                    )}{" "}
              {ports.length === 0 && `${t("This node has no free ports.")} `}
              {chosen !== undefined && (
                <Link
                  href={`/admin/nodes/${chosen}`}
                  className="font-medium underline underline-offset-4"
                >
                  {t("Add ports")}
                </Link>
              )}
            </>
          }
        >
          {(!isGame || ports.length === 0) && (
            <option value="">{t("None")}</option>
          )}
          {ports.map((port) => (
            <option key={port}>{port}</option>
          ))}
        </SelectField>
      )}
      {extraPorts && (
        <Field
          label={t("Extra ports")}
          name="extra_ports"
          maxLength={200}
          autoComplete="off"
          placeholder="27016, 28016"
          defaultValue={extraPorts.join(", ")}
          hint={t(
            "Optional, for games that need more than one, such as Rust and Valheim. Use free ports of this node, and enter the same numbers in the game's settings."
          )}
        />
      )}
    </>
  )
}
