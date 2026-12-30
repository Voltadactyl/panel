import { passImage } from "@/lib/pass-image"

/** The logo that this panel's admin chose. */
export async function GET(request: Request) {
  return passImage(request, "/logo")
}
