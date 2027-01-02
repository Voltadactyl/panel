import { getTranslate, title } from "@/lib/tolgee-server"

import { saveProfile } from "@/app/actions"
import { NameFields } from "@/components/account-fields"
import { ActionForm } from "@/components/action-form"
import { LanguagePicker } from "@/components/language-picker"
import { LoadError } from "@/components/load-error"
import { PictureForm } from "@/components/picture-form"
import { ScrollToHash } from "@/components/scroll-to-hash"
import { Section } from "@/components/section"
import { getOwnSession } from "@/lib/session"

export const generateMetadata = title("Settings")

export default async function Page() {
  const t = await getTranslate()

  const session = await getOwnSession()
  if (!session.ok) return <LoadError message={session.error} />
  const { user } = session.data

  return (
    <>
      <Section
        id="picture"
        title={t("Profile picture")}
        description={t(
          "It shows at the top of the panel, and admins see it next to your name."
        )}
      >
        <PictureForm id={user.id} picture={user.picture} />
      </Section>

      <Section
        id="name"
        title={t("Name")}
        description={t("Your username is {username}. It can't be changed.", {
          username: user.username,
        })}
      >
        <ActionForm
          action={saveProfile}
          submitLabel={t("Save name")}
          savedMessage={t("Saved")}
        >
          <NameFields firstName={user.first_name} lastName={user.last_name} />
        </ActionForm>
      </Section>

      <Section
        id="language"
        title={t("Language")}
        description={t(
          "Only for this browser. Until you choose one, the panel uses the language of your browser."
        )}
      >
        <LanguagePicker />
      </Section>
      <ScrollToHash />
    </>
  )
}
