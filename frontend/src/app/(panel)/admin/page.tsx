import type { Metadata } from "next"
import { Suspense } from "react"

import { removeAccount, setAdmin } from "@/app/actions"
import { AddAccountDialog } from "@/components/add-account-dialog"
import { LoadError } from "@/components/load-error"
import { RemoveButton } from "@/components/remove-button"
import { RoleButton } from "@/components/role-button"
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from "@/components/ui/table"
import type { Account } from "@/lib/api"
import { formatDate } from "@/lib/format"
import { authedApi, getSession } from "@/lib/session"

export const metadata: Metadata = { title: "Admin" }

export default function AdminPage() {
  return (
    <>
      <h1 className="wordmark mb-8 text-4xl">Admin</h1>
      <Suspense
        fallback={<p className="text-muted-foreground">Loading accounts…</p>}
      >
        <Accounts />
      </Suspense>
    </>
  )
}

async function Accounts() {
  const [accounts, session] = await Promise.all([
    authedApi<Account[]>("/users"),
    getSession(),
  ])
  if (!accounts.ok) return <LoadError message={accounts.error} />
  if (!session.ok) return <LoadError message={session.error} />

  return (
    <>
      <div className="mb-4 flex items-center justify-between gap-4">
        <h2 className="text-xl font-bold">Accounts</h2>
        <AddAccountDialog />
      </div>
      <Table className="text-base">
        <TableHeader>
          <TableRow className="hover:bg-transparent">
            <TableHead className="pl-0">Username</TableHead>
            <TableHead>Role</TableHead>
            <TableHead className="hidden text-right sm:table-cell">
              Added
            </TableHead>
            <TableHead>
              <span className="sr-only">Actions</span>
            </TableHead>
          </TableRow>
        </TableHeader>
        <TableBody>
          {accounts.data.map((account) => {
            const isYou = account.id === session.data.user?.id
            return (
              <TableRow key={account.id} className="hover:bg-transparent">
                <TableCell className="h-16 pl-0 font-semibold whitespace-normal break-all">
                  {account.username}
                  {isYou && (
                    <span className="font-normal text-muted-foreground">
                      {" "}
                      (you)
                    </span>
                  )}
                </TableCell>
                <TableCell>{account.is_admin ? "Admin" : "Member"}</TableCell>
                <TableCell className="hidden text-right text-muted-foreground sm:table-cell">
                  {formatDate(account.created_at)}
                </TableCell>
                <TableCell className="w-0 pr-0">
                  {!isYou && (
                    <div className="flex items-center justify-end gap-1">
                      <RoleButton
                        action={setAdmin.bind(
                          null,
                          account.id,
                          !account.is_admin
                        )}
                        label={account.is_admin ? "Make member" : "Make admin"}
                        name={account.username}
                      />
                      <RemoveButton
                        name={account.username}
                        action={removeAccount.bind(null, account.id)}
                        label="Remove account"
                        description="They're logged out right away and can't log in again."
                      />
                    </div>
                  )}
                </TableCell>
              </TableRow>
            )
          })}
        </TableBody>
      </Table>
    </>
  )
}
