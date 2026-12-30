import { cookies } from "next/headers"

import { passImage } from "@/lib/pass-image"
import { SESSION_COOKIE } from "@/lib/session-cookie"

/** Someone's profile picture, if the logged-in account may see it. */
export async function GET(
  request: Request,
  { params }: { params: Promise<{ id: string }> }
) {
  const { id } = await params
  if (!/^\d+$/.test(id)) return new Response(null, { status: 404 })
  const token = (await cookies()).get(SESSION_COOKIE)?.value
  return passImage(request, `/users/${id}/picture`, token)
}
