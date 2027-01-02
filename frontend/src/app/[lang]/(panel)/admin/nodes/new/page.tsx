import { getTranslate, title } from "@/lib/tolgee-server"
import Link from "next/link"
import { Suspense } from "react"

import { addWings } from "@/app/actions"
import { ActionForm, Choice, Field } from "@/components/action-form"
import { panelUrl } from "@/lib/session"

export const generateMetadata = title("Add node")

export default async function NewNodePage() {
  const t = await getTranslate()

  return (
    <div className="max-w-xl">
      <Link
        href="/admin/nodes"
        className="text-sm font-medium underline underline-offset-4"
      >
        {t("Back to nodes")}
      </Link>
      <h1 className="wordmark mt-4 mb-3 text-4xl">{t("Add node")}</h1>
      <p className="mb-10 text-muted-foreground">
        {t(
          "Connect another server that runs game servers from eggs with Wings. You can use the one from Pterodactyl or the one from Calagopus. After this step, you get the commands to install it."
        )}
      </p>
      <Suspense
        fallback={<p className="text-muted-foreground">{t("Loading…")}</p>}
      >
        <Form />
      </Suspense>
    </div>
  )
}

async function Form() {
  const t = await getTranslate()

  return (
    <ActionForm action={addWings} submitLabel={t("Add node")}>
      <Field
        label={t("Name")}
        name="name"
        required
        maxLength={40}
        autoComplete="off"
        placeholder={t("Games")}
      />
      <Field
        label={t("Address of the node")}
        name="url"
        required
        maxLength={300}
        inputMode="url"
        autoComplete="off"
        autoCapitalize="none"
        spellCheck={false}
        placeholder="https://node.example.com:8080"
        hint={t(
          "Where the panel reaches Wings. It uses port 8080, unless you enter another one."
        )}
      />
      <Choice
        type="checkbox"
        name="behind_proxy"
        value="on"
        label={t("It's behind a proxy that takes care of HTTPS")}
        hint={t(
          "Such as Traefik or Cloudflare. Let the proxy send everything to port 8080 on the node."
        )}
      />
      <Field
        label={t("Address of the panel")}
        name="panel_url"
        required
        maxLength={300}
        inputMode="url"
        autoComplete="off"
        autoCapitalize="none"
        spellCheck={false}
        defaultValue={await panelUrl()}
        hint={t("Where Wings reaches this panel")}
      />
      <Field
        label={t("SFTP port")}
        name="sftp_port"
        type="number"
        min={1}
        max={65535}
        required
        defaultValue="2022"
        className="w-32"
        hint={t(
          "For files. Has to be free on the node, and open for the panel."
        )}
      />
    </ActionForm>
  )
}
