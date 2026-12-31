import Link from "next/link"
import { Suspense } from "react"

import { AutoRefresh } from "@/components/auto-refresh"
import { LoadError } from "@/components/load-error"
import { ServiceTable } from "@/components/service-table"
import type { Service } from "@/lib/api"
import { authedApi, getSession } from "@/lib/session"

export default function ServicesPage() {
  return (
    <>
      <h1 className="wordmark mb-8 text-4xl">Services</h1>
      <Suspense
        fallback={<p className="text-muted-foreground">Loading services…</p>}
      >
        <Services />
      </Suspense>
    </>
  )
}

async function Services() {
  const [result, session] = await Promise.all([
    authedApi<Service[]>("/services"),
    getSession(),
  ])
  if (!result.ok) return <LoadError message={result.error} />

  return (
    <>
      <AutoRefresh seconds={5} />
      {result.data.length > 0 ? (
        <ServiceTable services={result.data} />
      ) : (
        <div className="bg-muted px-6 py-14 sm:px-10">
          <p className="text-xl font-bold">No services yet</p>
          <p className="mt-2 max-w-md text-muted-foreground">
            {session.ok && session.data.user?.is_admin ? (
              <>
                Add the first one in the admin panel, under{" "}
                <Link
                  href="/admin/services"
                  className="font-medium underline underline-offset-4"
                >
                  Services
                </Link>
                .
              </>
            ) : (
              "Services appear here once an admin gives you access to them."
            )}
          </p>
        </div>
      )}
    </>
  )
}
