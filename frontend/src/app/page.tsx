import { connection } from "next/server"
import { Suspense } from "react"

import { AddAppDialog } from "@/components/add-app-dialog"
import { LoadError } from "@/components/load-error"
import { RemoveAppButton } from "@/components/remove-app-button"
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from "@/components/ui/table"
import { api, type App } from "@/lib/api"
import { formatDate } from "@/lib/format"

export default function AppsPage() {
  return (
    <>
      <div className="mb-8 flex items-center justify-between gap-4">
        <h1 className="wordmark text-4xl">Apps</h1>
        <AddAppDialog />
      </div>
      <Suspense fallback={<p className="text-muted-foreground">Loading apps…</p>}>
        <Apps />
      </Suspense>
    </>
  )
}

async function Apps() {
  await connection()
  const result = await api<App[]>("/apps")
  if (!result.ok) return <LoadError message={result.error} />

  const apps = result.data
  if (apps.length === 0) {
    return (
      <div className="bg-muted px-6 py-14 sm:px-10">
        <p className="text-xl font-bold">No apps yet</p>
        <p className="mt-2 max-w-md text-muted-foreground">
          Add an app with its Docker image and port. Deploying isn&apos;t built
          yet, so for now the panel only saves the settings.
        </p>
      </div>
    )
  }

  return (
    <>
      <Table className="text-base">
        <TableHeader>
          <TableRow className="hover:bg-transparent">
            <TableHead className="pl-0">Name</TableHead>
            <TableHead>Image</TableHead>
            <TableHead className="hidden text-right sm:table-cell">Port</TableHead>
            <TableHead className="hidden text-right sm:table-cell">Added</TableHead>
            <TableHead>
              <span className="sr-only">Actions</span>
            </TableHead>
          </TableRow>
        </TableHeader>
        <TableBody>
          {apps.map((app) => (
            <TableRow key={app.id} className="hover:bg-transparent">
              <TableCell className="py-4 pl-0 font-semibold whitespace-normal break-words">
                {app.name}
              </TableCell>
              <TableCell className="whitespace-normal break-all text-muted-foreground">
                {app.image}
              </TableCell>
              <TableCell className="hidden text-right tabular-nums sm:table-cell">
                {app.port}
              </TableCell>
              <TableCell className="hidden text-right text-muted-foreground sm:table-cell">
                {formatDate(app.created_at)}
              </TableCell>
              <TableCell className="w-12 pr-0 text-right">
                <RemoveAppButton id={app.id} name={app.name} />
              </TableCell>
            </TableRow>
          ))}
        </TableBody>
      </Table>
      <p className="mt-6 text-sm text-muted-foreground">
        Deploying isn&apos;t built yet, so these apps are saved but not running.
      </p>
    </>
  )
}
