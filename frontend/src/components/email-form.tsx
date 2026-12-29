import { saveEmail } from "@/app/actions"
import { ActionForm, Field } from "@/components/action-form"

export function EmailForm({ savedMessage }: { savedMessage?: string }) {
  return (
    <ActionForm
      action={saveEmail}
      submitLabel="Change email"
      savedMessage={savedMessage}
    >
      <Field
        label="New email"
        name="email"
        type="email"
        required
        maxLength={254}
        autoComplete="email"
      />
      <Field
        label="Current password"
        name="current_password"
        type="password"
        required
        autoComplete="current-password"
      />
    </ActionForm>
  )
}
