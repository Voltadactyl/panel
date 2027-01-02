# Translations

The panel is in English, Dutch, German, French and Spanish. It uses the language of someone's browser, until they choose another one on the login page or under **Settings**. That choice is saved in the browser.

Emails, logs and the texts for AI assistants are only in English.

## Changing them with Tolgee

The texts are in `frontend/src/messages`. To change them with [Tolgee](https://tolgee.io):

1. In your Tolgee project, add the languages `en`, `nl`, `de`, `fr` and `es`, with `en` as the base. Turn on namespaces in its advanced settings.
2. Make a project API key there with every permission for keys and translations, including deleting keys, and put it in `TOLGEE_API_KEY` in your terminal. Don't commit it.
3. In `frontend`, run `pnpm messages:push` to send the texts to Tolgee. It adds new texts and removes the ones that the panel doesn't use anymore, but leaves the translations that are already there alone.
4. After changing something in Tolgee, run `pnpm messages:pull` and commit the files.

To change texts in the panel itself while developing, put the key in `NEXT_PUBLIC_TOLGEE_API_KEY` and `https://app.tolgee.io` in `NEXT_PUBLIC_TOLGEE_API_URL` in `frontend/.env.local`. Then hold Alt and click on a text. Never build the panel with this key, because everyone who opens the panel could read it.

## Adding a text

The English text is the key. Use it with `t("Save")`, and run `pnpm messages` to add it to the files. A text without a translation shows in English. Errors from the backend are translated by their English text too, and `{name}` stands for the part that changes.
