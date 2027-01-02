import type { NextRequest } from "next/server"

import { download } from "@/lib/download"

type Context = { params: Promise<{ id: string; backup: string }> }

export async function GET(request: NextRequest, { params }: Context) {
  const { id, backup } = await params
  return download(request, `/services/${Number(id)}/backups/${Number(backup)}`)
}
