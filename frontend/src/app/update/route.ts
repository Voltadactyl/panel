import type { PanelUpdate } from "@/lib/api"
import { authedApi } from "@/lib/session"

/** How an update goes, for the open page. It's gone while the panel restarts. */
export async function GET() {
  const result = await authedApi<PanelUpdate>("/update")
  if (!result.ok) return new Response(null, { status: 503 })
  const { version, is_updating } = result.data
  return Response.json({ version, is_updating })
}
