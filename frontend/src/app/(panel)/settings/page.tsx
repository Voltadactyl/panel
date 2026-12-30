import type { Metadata } from "next"

import { saveProfile } from "@/app/actions"
import { NameFields } from "@/components/account-fields"
import { ActionForm } from "@/components/action-form"
import { LoadError } from "@/components/load-error"
import { PictureForm } from "@/components/picture-form"
import { ScrollToHash } from "@/components/scroll-to-hash"
import { Section } from "@/components/section"
import { getOwnSession } from "@/lib/session"

export const metadata: Metadata = { title: "Settings" }

export default async function Page() {
  const session = await getOwnSession()
  if (!session.ok) return <LoadError message={session.error} />
  const { user } = session.data

  return (
    <>
      <Section
        id="picture"
        title="Profile picture"
        description="It shows at the top of the panel, and admins see it next to your name."
      >
        <PictureForm id={user.id} picture={user.picture} />
      </Section>

      <Section
        id="name"
        title="Name"
        description={`Your username is ${user.username}. It can't be changed.`}
      >
        <ActionForm
          action={saveProfile}
          submitLabel="Save name"
          savedMessage="Saved"
        >
          <NameFields firstName={user.first_name} lastName={user.last_name} />
        </ActionForm>
      </Section>
      <ScrollToHash />
    </>
  )
}
