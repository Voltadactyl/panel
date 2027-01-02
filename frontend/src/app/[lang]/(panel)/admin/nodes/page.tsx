import { getTranslate, title } from "@/lib/tolgee-server"
import Link from "next/link"
import { Suspense } from "react"

import { removeNode } from "@/app/actions"
import { AutoRefresh } from "@/components/auto-refresh"
import { LoadError } from "@/components/load-error"
import { RemoveButton } from "@/components/remove-button"
import { ServerUsage } from "@/components/server-usage"
import { StatusDot } from "@/components/service-status"
import { buttonVariants } from "@/components/ui/button"
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from "@/components/ui/table"
import type { Node } from "@/lib/api"
import { formatBytes } from "@/lib/format"
import { authedApi, getSession } from "@/lib/session"

export const generateMetadata = title("Nodes")

export default async function NodesPage() {
  const t = await getTranslate()

  return (
    <>
      <Suspense
        fallback={
          <>
            <h1 className="wordmark mb-8 text-4xl">{t("Nodes")}</h1>
            <p className="text-muted-foreground">{t("Loading nodes…")}</p>
          </>
        }
      >
        <Nodes />
      </Suspense>
      <h2 className="mt-14 mb-6 text-xl font-bold">{t("This server")}</h2>
      <Suspense
        fallback={
          <p className="text-muted-foreground">{t("Loading server…")}</p>
        }
      >
        <ServerUsage />
      </Suspense>
      <AutoRefresh seconds={5} />
    </>
  )
}

async function Nodes() {
  const t = await getTranslate()

  const [result, session] = await Promise.all([
    authedApi<Node[]>("/nodes"),
    getSession(),
  ])
  const isAdmin = session.ok && !!session.data.user?.is_admin

  return (
    <>
      <div className="mb-8 flex items-start justify-between gap-4">
        <div>
          <h1 className="wordmark text-4xl">{t("Nodes")}</h1>
          <p className="mt-3 text-muted-foreground">
            {t(
              "The servers your services run on. Other servers run the game servers from eggs with Wings, and everything else runs on this one."
            )}
          </p>
        </div>
        {isAdmin && (
          <Link
            href="/admin/nodes/new"
            className={buttonVariants({ size: "lg", className: "px-4" })}
          >
            {t("Add node")}
          </Link>
        )}
      </div>
      {result.ok ? (
        <NodeTable nodes={result.data} isAdmin={isAdmin} />
      ) : (
        <LoadError message={result.error} />
      )}
    </>
  )
}

async function NodeTable({
  nodes,
  isAdmin,
}: {
  nodes: Node[]
  isAdmin: boolean
}) {
  const t = await getTranslate()

  return (
    <Table className="text-base">
      <TableHeader>
        <TableRow className="hover:bg-transparent">
          <TableHead className="pl-0">{t("Name")}</TableHead>
          <TableHead>{t("Status")}</TableHead>
          <TableHead className="hidden sm:table-cell">{t("Size")}</TableHead>
          <TableHead className="hidden text-right sm:table-cell">
            {t("Services")}
          </TableHead>
          {isAdmin && (
            <TableHead>
              <span className="sr-only">{t("Actions")}</span>
            </TableHead>
          )}
        </TableRow>
      </TableHeader>
      <TableBody>
        {nodes.map((node) => (
          <TableRow key={node.id} className="hover:bg-transparent">
            <TableCell className="py-4 pl-0 whitespace-normal break-words">
              {isAdmin ? (
                <Link
                  href={`/admin/nodes/${node.id}`}
                  className="font-semibold underline underline-offset-4"
                >
                  {node.name}
                </Link>
              ) : (
                <span className="font-semibold">{node.name}</span>
              )}
              {node.address && (
                <span className="block text-sm break-all text-muted-foreground">
                  {node.address}
                </span>
              )}
              {node.error && (
                <span className="mt-1 block max-w-md text-sm text-destructive">
                  {node.error}
                </span>
              )}
            </TableCell>
            <TableCell>
              <StatusDot good={node.online}>
                {node.online ? t("Online") : t("Offline")}
              </StatusDot>
            </TableCell>
            <TableCell className="hidden text-muted-foreground sm:table-cell">
              {node.cpus && node.memory ? (
                <>
                  {t("{cpus, plural, one {# core} other {# cores}}", {
                    cpus: node.cpus,
                  })}
                  {", "}
                  {formatBytes(node.memory)}
                  {(node.wings_version || node.docker_version) && (
                    <span className="block text-sm">
                      {node.wings_version ??
                        t("Docker {docker_version}", {
                          docker_version: node.docker_version,
                        })}
                    </span>
                  )}
                </>
              ) : (
                t("Unknown")
              )}
            </TableCell>
            <TableCell className="hidden text-right tabular-nums sm:table-cell">
              {node.services}
            </TableCell>
            {isAdmin && (
              <TableCell className="w-12 pr-0 text-right">
                {!node.local && (
                  <RemoveButton
                    name={node.name}
                    action={removeNode.bind(null, node.id)}
                    label={t("Remove node")}
                    description={t(
                      "The panel disconnects from this server. Nothing on the server itself is deleted."
                    )}
                  />
                )}
              </TableCell>
            )}
          </TableRow>
        ))}
      </TableBody>
    </Table>
  )
}
