import { Field } from "@/components/action-form"

export function NameFields({
  firstName,
  lastName,
}: {
  firstName?: string
  lastName?: string
}) {
  return (
    <div className="grid gap-5 sm:grid-cols-2">
      <Field
        label="First name"
        name="first_name"
        required
        maxLength={60}
        autoComplete="given-name"
        defaultValue={firstName}
      />
      <Field
        label="Last name"
        name="last_name"
        required
        maxLength={60}
        autoComplete="family-name"
        defaultValue={lastName}
      />
    </div>
  )
}

/** Everything a new account needs. */
export function NewAccountFields() {
  return (
    <>
      <NameFields />
      <Field
        label="Email"
        name="email"
        type="email"
        required
        maxLength={254}
        autoComplete="email"
      />
      <Field
        label="Username"
        name="username"
        required
        maxLength={32}
        autoComplete="username"
        autoCapitalize="none"
        spellCheck={false}
        hint="Lowercase letters, numbers, hyphens and underscores"
      />
      <Field
        label="Password"
        name="password"
        type="password"
        required
        autoComplete="new-password"
        hint="At least 12 characters"
      />
    </>
  )
}
