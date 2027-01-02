import { cookies, headers } from "next/headers"

import { backendMessages, translate } from "@/lib/backend-messages"
import {
  isLanguage,
  LANGUAGE_COOKIE,
  preferred,
  type Language,
} from "@/lib/i18n"

/** The language of who asks. Unlike the page's language, actions can use this too. */
export async function requestLanguage(): Promise<Language> {
  const chosen = (await cookies()).get(LANGUAGE_COOKIE)?.value
  return isLanguage(chosen)
    ? chosen
    : preferred((await headers()).get("accept-language"))
}

/** Translates a text that's made on the server, such as an error. */
export async function say(text: string): Promise<string> {
  const messages = await backendMessages(await requestLanguage())
  return messages ? translate(text, messages) : text
}
