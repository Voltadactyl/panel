import { addDatabase, removeDatabase } from "@/app/actions"
import { ActionForm, Field, SelectField } from "@/components/action-form"
import { Copyable } from "@/components/copyable"
import { RemoveButton } from "@/components/remove-button"
import type { Databases as Data } from "@/lib/api"

/** The databases of a service, and a form to add one. */
export function Databases({
  id,
  data: { databases, hosts },
}: {
  id: number
  data: Data
}) {
  return (
    <section>
      <h2 className="text-xl font-bold">Databases</h2>
      <p className="mt-1 mb-6 max-w-xl text-muted-foreground">
        {hosts.length > 0 || databases.length > 0
          ? "Each one has its own user, who can't open other databases."
          : "To add one here, first add a PostgreSQL, MySQL or MariaDB service on the same node."}
      </p>
      {databases.map(({ id: database, name, host, reachable, connection }) => (
        <div key={database} className="mb-8">
          <div className="flex items-center justify-between gap-4">
            <h3 className="font-semibold break-all">
              {name}{" "}
              <span className="font-normal text-muted-foreground">
                on {host}
              </span>
            </h3>
            <RemoveButton
              name={name}
              action={removeDatabase.bind(null, id, database)}
              label="Remove database"
              description="This permanently deletes the database with everything in it."
            />
          </div>
          {!reachable && (
            <p className="my-3 border-l-4 border-destructive bg-muted p-4">
              {host} is on another node, so this service can&apos;t reach it by
              name.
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
          submitLabel="Add database"
          className="max-w-md"
        >
          <Field
            label="Name"
            name="name"
            required
            maxLength={16}
            pattern="[a-z0-9_]+"
            title="Lowercase letters, digits and underscores"
            autoComplete="off"
            autoCapitalize="none"
            placeholder="luckperms"
            hint={`Gets s${id}_ in front, so that it's unique.`}
          />
          <SelectField
            label="Database service"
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
