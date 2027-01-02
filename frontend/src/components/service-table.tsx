import { getTranslate } from "@/lib/tolgee-server"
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

export async function ServiceTable({ services }: { services: Service[] }) {
  const t = await getTranslate()

  const manyNodes = services.some((service) => service.node)

  return (
    <Table className="text-base">
      <TableHeader>
        <TableRow className="hover:bg-transparent">
          <TableHead className="pl-0">{t("Name")}</TableHead>
          <TableHead>{t("Status")}</TableHead>
          {manyNodes && (
            <TableHead className="hidden sm:table-cell">{t("Node")}</TableHead>
          )}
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
            {manyNodes && (
              <TableCell className="hidden whitespace-normal sm:table-cell">
                {service.node ?? t("This server")}
              </TableCell>
            )}
          </TableRow>
        ))}
      </TableBody>
    </Table>
  )
}
