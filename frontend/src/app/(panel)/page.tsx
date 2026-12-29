import Link from "next/link"
import { Suspense } from "react"

import { AddService } from "@/components/add-service"
import { AutoRefresh } from "@/components/auto-refresh"
import { LoadError } from "@/components/load-error"
import { ServiceStatus } from "@/components/service-status"
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from "@/components/ui/table"
import type { Service, Template } from "@/lib/api"
import { formatDate } from "@/lib/format"
import { authedApi, getSession } from "@/lib/session"

export default function ServicesPage() {
  return (
    <Suspense
      fallback={
        <>
          <h1 className="wordmark mb-8 text-4xl">Services</h1>
          <p className="text-muted-foreground">Loading services…</p>
        </>
      }
    >
      <Services />
    </Suspense>
  )
}

async function Services() {
  const [result, session] = await Promise.all([
    authedApi<Service[]>("/services"),
    getSession(),
  ])
  const isAdmin = session.ok && !!session.data.user?.is_admin
  const templates = isAdmin
    ? await authedApi<Template[]>("/templates")
    : undefined

  return (
    <>
      <div className="mb-8 flex flex-wrap items-center justify-between gap-x-4 gap-y-5">
        <h1 className="wordmark text-4xl">Services</h1>
        {templates?.ok && <AddService templates={templates.data} />}
      </div>
      <AutoRefresh seconds={5} />
      {!result.ok ? (
        <LoadError message={result.error} />
      ) : result.data.length === 0 ? (
        <div className="bg-muted px-6 py-14 sm:px-10">
          <p className="text-xl font-bold">No services yet</p>
          <p className="mt-2 max-w-md text-muted-foreground">
            {isAdmin
              ? "Add a database, an app from a template, or your own Docker image."
              : "Services appear here once an admin adds them."}
          </p>
        </div>
      ) : (
        <ServiceTable services={result.data} isAdmin={isAdmin} />
      )}
    </>
  )
}

function ServiceTable({
  services,
  isAdmin,
}: {
  services: Service[]
  isAdmin: boolean
}) {
  const manyNodes = services.some((service) => service.node)

  return (
    <Table className="text-base">
      <TableHeader>
        <TableRow className="hover:bg-transparent">
          <TableHead className="pl-0">Name</TableHead>
          <TableHead>Status</TableHead>
          <TableHead className="hidden sm:table-cell">Image</TableHead>
          {manyNodes && (
            <TableHead className="hidden sm:table-cell">Node</TableHead>
          )}
          <TableHead className="hidden pr-0 text-right sm:table-cell">
            Added
          </TableHead>
        </TableRow>
      </TableHeader>
      <TableBody>
        {services.map((service) => (
          <TableRow key={service.id} className="hover:bg-transparent">
            <TableCell className="py-4 pl-0 font-semibold whitespace-normal break-words">
              {isAdmin ? (
                <Link
                  href={`/services/${service.id}`}
                  className="rounded-sm underline decoration-border decoration-2 underline-offset-4 outline-none hover:decoration-primary focus-visible:ring-3 focus-visible:ring-ring/50"
                >
                  {service.name}
                </Link>
              ) : (
                service.name
              )}
            </TableCell>
            <TableCell>
              <ServiceStatus status={service.status} />
            </TableCell>
            <TableCell className="hidden whitespace-normal break-all text-muted-foreground sm:table-cell">
              {service.image}
            </TableCell>
            {manyNodes && (
              <TableCell className="hidden whitespace-normal sm:table-cell">
                {service.node ?? "This server"}
              </TableCell>
            )}
            <TableCell className="hidden pr-0 text-right text-muted-foreground sm:table-cell">
              {formatDate(service.created_at)}
            </TableCell>
          </TableRow>
        ))}
      </TableBody>
    </Table>
  )
}
