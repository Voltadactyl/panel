import { notFound } from "next/navigation"
import { cache } from "react"

import type { Permission, ServiceDetails } from "@/lib/api"
import { authedApi } from "@/lib/session"

export type ServiceProps = { params: Promise<{ id: string }> }

const load = cache((id: number) => authedApi<ServiceDetails>(`/services/${id}`))

/** The service of the current page. Its layout shows what went wrong, if anything did. */
export async function getService(params: ServiceProps["params"]) {
  const id = Number((await params).id)
  if (!Number.isSafeInteger(id)) notFound()
  const result = await load(id)
  if (!result.ok && result.status === 404) notFound()
  return result
}

/** Whether the logged-in account may do this with a service. The backend checks it again. */
export function may(
  service: ServiceDetails,
  permission: Permission | "admin"
): boolean {
  return service.permissions.includes(permission)
}
