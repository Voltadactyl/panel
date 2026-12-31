import type { Metadata } from "next"
import Link from "next/link"
import { notFound } from "next/navigation"
import { Suspense } from "react"

import { addAllocations, chooseBucket, removeAllocation } from "@/app/actions"
import { ActionButton } from "@/components/action-button"
import { ActionForm, Field, SelectField } from "@/components/action-form"
import { AutoRefresh } from "@/components/auto-refresh"
import { LoadError } from "@/components/load-error"
import { StatusDot } from "@/components/service-status"
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from "@/components/ui/table"
import { WingsInstall } from "@/components/wings-install"
import type { Allocation, Bucket, Node, WingsSetup } from "@/lib/api"
import { authedApi } from "@/lib/session"

export const metadata: Metadata = { title: "Node" }

type Props = { params: Promise<{ id: string }> }

export default function NodePage({ params }: Props) {
  return (
    <>
      <Link
        href="/admin/nodes"
        className="text-sm font-medium underline underline-offset-4"
      >
        Back to nodes
      </Link>
      <Suspense
        fallback={<p className="mt-4 text-muted-foreground">Loading node…</p>}
      >
        <Content params={params} />
      </Suspense>
    </>
  )
}

async function Content({ params }: Props) {
  const id = Number((await params).id)
  const [nodes, allocations, buckets] = await Promise.all([
    authedApi<Node[]>("/nodes"),
    authedApi<Allocation[]>("/allocations"),
    authedApi<Bucket[]>("/buckets"),
  ])
  if (!nodes.ok) return <LoadError message={nodes.error} />
  if (!allocations.ok) return <LoadError message={allocations.error} />
  const node = nodes.data.find((node) => node.id === id)
  if (!node) notFound()
  const wings = node.wings
    ? await authedApi<WingsSetup>(`/nodes/${id}/wings`)
    : undefined
  const setup = wings?.ok ? wings : undefined
  const ports = allocations.data.filter(({ node_id }) => node_id === id)

  return (
    <>
      <h1 className="wordmark mt-4 text-4xl break-words">{node.name}</h1>
      <p className="mt-3 mb-12 flex flex-wrap gap-x-5 gap-y-1">
        <StatusDot good={node.online}>
          {node.online ? "Online" : "Offline"}
        </StatusDot>
        {node.address && (
          <span className="break-all text-muted-foreground">
            {node.address}
          </span>
        )}
      </p>

      {!node.local && !node.wings && (
        <p className="mb-12 max-w-xl bg-muted px-5 py-4">
          New nodes always use Wings, and this one doesn&apos;t. It keeps
          working. To stop using it, move its services to another node and then
          remove it.
        </p>
      )}

      {setup ? (
        <section className="mb-12">
          <h2 className="text-xl font-bold">Install Wings</h2>
          <p className="mt-1 mb-6 max-w-xl text-muted-foreground">
            Run these on the server, as root. Both kinds work the same here.
            Backups stay on the node.
          </p>
          {node.error && (
            <p className="mb-6 max-w-xl text-sm text-destructive">
              {node.error}
            </p>
          )}
          <WingsInstall setup={setup.data} />
          {!node.online && <AutoRefresh seconds={5} />}
        </section>
      ) : (
        <Backups node={node} buckets={buckets.ok ? buckets.data : []} />
      )}

      <h2 className="text-xl font-bold">Allocations</h2>
      <p className="mt-1 mb-6 max-w-xl text-muted-foreground">
        The ports on this node that services can open to the internet. Adding
        one here doesn&apos;t open it yet.
      </p>
      <ActionForm
        action={addAllocations.bind(null, id)}
        submitLabel="Add ports"
        savedMessage="Added"
        className="mb-10 max-w-md"
      >
        <Field
          label="Ports"
          name="ports"
          required
          autoComplete="off"
          placeholder="25565-25570"
          hint="A port, a range, or several separated by commas"
        />
      </ActionForm>
      {ports.length === 0 ? (
        <p className="text-muted-foreground">No ports yet.</p>
      ) : (
        <Table className="max-w-xl text-base">
          <TableHeader>
            <TableRow className="hover:bg-transparent">
              <TableHead className="pl-0">Port</TableHead>
              <TableHead>Used by</TableHead>
              <TableHead>
                <span className="sr-only">Actions</span>
              </TableHead>
            </TableRow>
          </TableHeader>
          <TableBody>
            {ports.map(({ port, service_id, service_name }) => (
              <TableRow key={port} className="h-12 hover:bg-transparent">
                <TableCell className="pl-0 font-semibold tabular-nums">
                  {port}
                </TableCell>
                <TableCell>
                  {service_id ? (
                    <Link
                      href={`/services/${service_id}`}
                      className="underline underline-offset-4"
                    >
                      {service_name}
                    </Link>
                  ) : (
                    <span className="text-muted-foreground">Free</span>
                  )}
                </TableCell>
                <TableCell className="pr-0 text-right">
                  {!service_id && (
                    <ActionButton
                      action={removeAllocation.bind(null, id, port)}
                      label="Remove"
                      name={`port ${port}`}
                    />
                  )}
                </TableCell>
              </TableRow>
            ))}
          </TableBody>
        </Table>
      )}
    </>
  )
}

function Backups({ node, buckets }: { node: Node; buckets: Bucket[] }) {
  // Wings keeps them on the node.
  if (node.wings) return null
  return (
    <>
      <h2 className="text-xl font-bold">Backups</h2>
      <p className="mt-1 mb-6 max-w-xl text-muted-foreground">
        Where new backups of this node&apos;s services go. Add S3 buckets under{" "}
        <Link href="/admin/storage" className="underline underline-offset-4">
          Storage
        </Link>
        .
      </p>
      <ActionForm
        action={chooseBucket.bind(null, node.id)}
        submitLabel="Save"
        savedMessage="Saved"
        className="mb-12 max-w-md"
      >
        <SelectField
          label="Keep them"
          name="bucket_id"
          defaultValue={String(node.bucket_id ?? "")}
        >
          <option value="">On the node itself</option>
          {buckets.map(({ id, bucket, endpoint }) => (
            <option key={id} value={id}>
              In {bucket} ({new URL(endpoint).hostname})
            </option>
          ))}
        </SelectField>
      </ActionForm>
    </>
  )
}
