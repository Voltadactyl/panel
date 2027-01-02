import { getTranslate } from "@/lib/tolgee-server"
import { saveEmail } from "@/app/actions"
import { ActionForm, Field } from "@/components/action-form"

export async function EmailForm({ savedMessage }: { savedMessage?: string }) {
  const t = await getTranslate()

  return (
    <ActionForm
      action={saveEmail}
      submitLabel={t("Change email")}
      savedMessage={savedMessage}
    >
      <Field
        label={t("New email")}
        name="email"
        type="email"
        required
        maxLength={254}
        autoComplete="email"
      />
      <Field
        label={t("Current password")}
        name="current_password"
        type="password"
        required
        autoComplete="current-password"
      />
    </ActionForm>
  )
}
