import { getTranslate } from "@/lib/tolgee-server"
import { addDatabase, removeDatabase } from "@/app/actions"
import { ActionForm, Field, SelectField } from "@/components/action-form"
import { Copyable } from "@/components/copyable"
import { RemoveButton } from "@/components/remove-button"
import type { Databases as Data } from "@/lib/api"

/** The databases of a service, and a form to add one. */
export async function Databases({
  id,
  data: { databases, hosts },
}: {
  id: number
  data: Data
}) {
  const t = await getTranslate()

  return (
    <section>
      <h2 className="text-xl font-bold">{t("Databases")}</h2>
      <p className="mt-1 mb-6 max-w-xl text-muted-foreground">
        {hosts.length > 0 || databases.length > 0
          ? t("Each one has its own user, who can't open other databases.")
          : t(
              "To add one here, first add a PostgreSQL, MySQL or MariaDB service on the same node."
            )}
      </p>
      {databases.map(({ id: database, name, host, reachable, connection }) => (
        <div key={database} className="mb-8">
          <div className="flex items-center justify-between gap-4">
            <h3 className="font-semibold break-all">
              {name}{" "}
              <span className="font-normal text-muted-foreground">
                {t("on {host}", { host })}
              </span>
            </h3>
            <RemoveButton
              name={name}
              action={removeDatabase.bind(null, id, database)}
              label={t("Remove database")}
              description={t(
                "This permanently deletes the database with everything in it."
              )}
            />
          </div>
          {!reachable && (
            <p className="my-3 border-l-4 border-destructive bg-muted p-4">
              {t(
                "{host} is on another node, so this service can't reach it by name.",
                { host }
              )}
            </p>
          )}
          <dl className="mt-2 border-t">
            {connection.map((detail) => (
              <Copyable key={detail.label} {...detail} />
            ))}
          </dl>
        </div>
      ))}
      {hosts.length > 0 && (
        <ActionForm
          action={addDatabase.bind(null, id)}
          submitLabel={t("Add database")}
          className="max-w-md"
        >
          <Field
            label={t("Name")}
            name="name"
            required
            maxLength={16}
            pattern="[a-z0-9_]+"
            title={t("Lowercase letters, digits and underscores")}
            autoComplete="off"
            autoCapitalize="none"
            placeholder="luckperms"
            hint={t("Gets s{id}_ in front, so that it's unique.", { id })}
          />
          <SelectField
            label={t("Database service")}
            name="host_id"
            defaultValue={String(hosts[0].id)}
          >
            {hosts.map((host) => (
              <option key={host.id} value={host.id}>
                {host.name}
              </option>
            ))}
          </SelectField>
        </ActionForm>
      )}
    </section>
  )
}
