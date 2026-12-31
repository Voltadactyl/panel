import Link from "next/link"

import { ServiceStatus } from "@/components/service-status"
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from "@/components/ui/table"
import type { Service } from "@/lib/api"
import { formatDate } from "@/lib/format"

export function ServiceTable({ services }: { services: Service[] }) {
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
              <Link
                href={`/services/${service.id}`}
                className="rounded-sm underline decoration-border decoration-2 underline-offset-4 outline-none hover:decoration-primary focus-visible:ring-3 focus-visible:ring-ring/50"
              >
                {service.name}
              </Link>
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
