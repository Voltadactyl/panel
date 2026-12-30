import type { Metadata } from "next"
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

export const metadata: Metadata = { title: "Nodes" }

export default function NodesPage() {
  return (
    <>
      <Suspense
        fallback={
          <>
            <h1 className="wordmark mb-8 text-4xl">Nodes</h1>
            <p className="text-muted-foreground">Loading nodes…</p>
          </>
        }
      >
        <Nodes />
      </Suspense>
      <h2 className="mt-14 mb-6 text-xl font-bold">This server</h2>
      <Suspense
        fallback={<p className="text-muted-foreground">Loading server…</p>}
      >
        <ServerUsage />
      </Suspense>
      <AutoRefresh seconds={5} />
    </>
  )
}

async function Nodes() {
  const [result, session] = await Promise.all([
    authedApi<Node[]>("/nodes"),
    getSession(),
  ])
  const isAdmin = session.ok && !!session.data.user?.is_admin

  return (
    <>
      <div className="mb-8 flex items-start justify-between gap-4">
        <div>
          <h1 className="wordmark text-4xl">Nodes</h1>
          <p className="mt-3 text-muted-foreground">
            The servers your services run on. Nodes with Wings run the game
            servers from eggs.
          </p>
        </div>
        {isAdmin && (
          <div className="flex flex-wrap justify-end gap-2">
            <Link
              href="/admin/nodes/new/wings"
              className={buttonVariants({
                size: "lg",
                variant: "outline",
                className: "px-4",
              })}
            >
              Add Wings node
            </Link>
            <Link
              href="/admin/nodes/new"
              className={buttonVariants({ size: "lg", className: "px-4" })}
            >
              Add node
            </Link>
          </div>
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

function NodeTable({ nodes, isAdmin }: { nodes: Node[]; isAdmin: boolean }) {
  return (
    <Table className="text-base">
      <TableHeader>
        <TableRow className="hover:bg-transparent">
          <TableHead className="pl-0">Name</TableHead>
          <TableHead>Status</TableHead>
          <TableHead className="hidden sm:table-cell">Size</TableHead>
          <TableHead className="hidden text-right sm:table-cell">
            Services
          </TableHead>
          {isAdmin && (
            <TableHead>
              <span className="sr-only">Actions</span>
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
                {node.online ? "Online" : "Offline"}
              </StatusDot>
            </TableCell>
            <TableCell className="hidden text-muted-foreground sm:table-cell">
              {node.cpus && node.memory ? (
                <>
                  {node.cpus} {node.cpus === 1 ? "core" : "cores"},{" "}
                  {formatBytes(node.memory)}
                  {(node.wings_version || node.docker_version) && (
                    <span className="block text-sm">
                      {node.wings_version ?? `Docker ${node.docker_version}`}
                    </span>
                  )}
                </>
              ) : (
                "Unknown"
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
                    label="Remove node"
                    description="The panel disconnects from this server. Nothing on the server itself is deleted."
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
