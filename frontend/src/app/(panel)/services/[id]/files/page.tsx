import type { Metadata } from "next"
import { Suspense } from "react"

import { Copyable } from "@/components/copyable"
import { FileManager } from "@/components/file-manager"
import { NoAccess } from "@/components/no-access"
import { getService, may, type ServiceProps } from "@/lib/service"
import { getSession, serverName } from "@/lib/session"

export const metadata: Metadata = { title: "Files" }

export default function Page({ params }: ServiceProps) {
  return (
    <Suspense fallback={<p className="text-muted-foreground">Loading…</p>}>
      <Files params={params} />
    </Suspense>
  )
}

async function Files({ params }: ServiceProps) {
  const [result, session, host] = await Promise.all([
    getService(params),
    getSession(),
    serverName(),
  ])
  if (!result.ok) return null
  if (!may(result.data, "files")) return <NoAccess />
  const { id, wings, node_host } = result.data
  // Wings has its own SFTP server on the node.
  const port = wings ? String(wings.sftp_port) : process.env.SFTP_PORT
  const username = session.ok ? session.data.user?.username : undefined

  return (
    <>
      <FileManager id={id} onWings={!!wings} />
      <section>
        <h2 className="text-xl font-bold">SFTP</h2>
        {port ? (
          <>
            <p className="mt-1 mb-3 max-w-xl text-muted-foreground">
              For large uploads, open these files in a program such as FileZilla
              or WinSCP. The password is the one of your panel account.
            </p>
            <dl className="border-t">
              <Copyable
                label="Host"
                value={(wings && node_host) || host}
                secret={false}
              />
              <Copyable label="Port" value={port} secret={false} />
              <Copyable
                label="Username"
                value={`${username}.${wings?.name ?? id}`}
                secret={false}
              />
            </dl>
          </>
        ) : (
          <p className="mt-1 max-w-xl text-muted-foreground">
            SFTP is off. To open these files in a program such as FileZilla, set
            SFTP_PORT to a free port, such as 2022, in the panel&apos;s
            environment and deploy it again.
          </p>
        )}
      </section>
    </>
  )
}
