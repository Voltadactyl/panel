import type { Translate } from "@/lib/i18n"
import { getTranslate } from "@/lib/tolgee-server"
import { removeMember, saveMember } from "@/app/actions"
import { ActionForm, Choice, Field } from "@/components/action-form"
import { Avatar } from "@/components/avatar"
import { RemoveButton } from "@/components/remove-button"
import type { Member } from "@/lib/api"
import { PERMISSIONS } from "@/lib/permissions"

/** Who can use a service besides the admins, and for what. */
export async function Members({
  id,
  members,
}: {
  id: number
  members: Member[]
}) {
  const t = await getTranslate()

  return (
    <section>
      <h2 className="text-xl font-bold">{t("Users")}</h2>
      <p className="mt-1 mb-6 max-w-xl text-muted-foreground">
        {t(
          "People here can use this service without being an admin. Admins can always use every service."
        )}
      </p>
      {members.length > 0 && (
        <ul className="mb-10 border-t">
          {members.map((member) => (
            <li key={member.user_id} className="border-b py-3">
              <div className="flex items-center justify-between gap-4">
                <div className="flex min-w-0 items-center gap-3">
                  <Avatar
                    id={member.user_id}
                    picture={member.picture}
                    className="size-10"
                  />
                  <div className="min-w-0">
                    <p className="font-semibold break-words">
                      {`${member.first_name} ${member.last_name}`.trim() ||
                        member.username}
                    </p>
                    <p className="text-sm break-words text-muted-foreground">
                      {member.username}
                    </p>
                  </div>
                </div>
                <RemoveButton
                  name={member.username}
                  action={removeMember.bind(null, id, member.user_id)}
                  label={t("Remove access")}
                  description={t(
                    "They can't see or use this service anymore. Their account stays."
                  )}
                />
              </div>
              <details className="mt-1">
                <summary className="cursor-pointer text-sm">
                  {describe(member, t)}
                </summary>
                <ActionForm
                  // Starts over with what's saved.
                  key={member.permissions.join()}
                  action={saveMember.bind(null, id)}
                  submitLabel={t("Save access")}
                  savedMessage={t("Saved")}
                  className="mt-4 mb-3"
                >
                  <input
                    type="hidden"
                    name="username"
                    value={member.username}
                  />
                  <Permissions chosen={member.permissions} />
                </ActionForm>
              </details>
            </li>
          ))}
        </ul>
      )}
      <h3 className="mb-4 font-bold">{t("Add someone")}</h3>
      <ActionForm
        action={saveMember.bind(null, id)}
        submitLabel={t("Give access")}
        savedMessage={t("Added")}
      >
        <div className="max-w-md">
          <Field
            label={t("Username or email")}
            name="username"
            required
            autoComplete="off"
            autoCapitalize="none"
            spellCheck={false}
            hint={t("They need an account on this panel first.")}
          />
        </div>
        <Permissions chosen={["console", "power"]} />
      </ActionForm>
    </section>
  )
}

function describe({ permissions }: Member, t: Translate): string {
  const labels = PERMISSIONS.filter(({ id }) => permissions.includes(id)).map(
    ({ label }) => t(label)
  )
  return labels.join(", ") || t("Can only see its status")
}

async function Permissions({ chosen }: { chosen: string[] }) {
  const t = await getTranslate()

  return (
    <fieldset className="grid max-w-3xl gap-x-8 gap-y-4 sm:grid-cols-2">
      <legend className="mb-3 text-sm font-medium">
        {t("What they can do")}
      </legend>
      {PERMISSIONS.map(({ id, label, hint }) => (
        <Choice
          key={id}
          type="checkbox"
          name="permission"
          value={id}
          label={t(label)}
          hint={t(hint)}
          defaultChecked={chosen.includes(id)}
        />
      ))}
    </fieldset>
  )
}
