import { getTranslate } from "@/lib/tolgee-server"
/** Instead of a part of a service that someone can't use. */
export async function NoAccess() {
  const t = await getTranslate()

  return (
    <p className="text-muted-foreground">
      {t(
        "You don't have access to this part. Ask an admin of this panel if you need it."
      )}
    </p>
  )
}
