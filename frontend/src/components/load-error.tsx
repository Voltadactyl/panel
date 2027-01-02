import { getTranslate } from "@/lib/tolgee-server"
export async function LoadError({ message }: { message: string }) {
  const t = await getTranslate()

  return (
    <div
      role="alert"
      className="border-l-4 border-destructive bg-muted px-5 py-4"
    >
      <p className="font-semibold">{t("Couldn't load this page")}</p>
      <p className="mt-1 text-muted-foreground">{message}</p>
    </div>
  )
}
