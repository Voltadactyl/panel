import type { NextRequest } from "next/server"

import { download } from "@/lib/download"

type Context = { params: Promise<{ id: string }> }

export async function GET(request: NextRequest, { params }: Context) {
  const { id } = await params
  return download(request, `/eggs/${Number(id)}/file`)
}
