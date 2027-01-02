"use client"

import { useTranslate } from "@tolgee/react"
import { useRef, useState, useTransition } from "react"

import { removePicture, savePicture, type FormState } from "@/app/actions"
import { Avatar } from "@/components/avatar"
import { Button } from "@/components/ui/button"
import { cropPicture } from "@/lib/picture"

/** Shows your profile picture, with buttons to choose another one or remove it. */
export function PictureForm({
  id,
  picture,
}: {
  id: number
  picture: string | null
}) {
  const { t } = useTranslate()

  const input = useRef<HTMLInputElement>(null)
  const [state, setState] = useState<FormState>({})
  const [pending, startTransition] = useTransition()

  function upload(file: File) {
    startTransition(async () => {
      const image = await cropPicture(file)
      if (!image) {
        setState({
          error: t("This file isn't an image that your browser knows."),
        })
        return
      }
      const form = new FormData()
      form.set("picture", image)
      setState(await savePicture(form))
    })
  }

  return (
    <div className="flex items-center gap-5">
      <Avatar
        id={id}
        picture={picture}
        className={picture ? "size-24" : "size-24 text-muted-foreground"}
      />
      <div>
        <div className="flex flex-wrap gap-2">
          <input
            ref={input}
            type="file"
            accept="image/*"
            className="hidden"
            aria-label={t("Profile picture")}
            onChange={({ target }) => {
              const file = target.files?.[0]
              // So that the same file can be picked again.
              target.value = ""
              if (file) upload(file)
            }}
          />
          <Button
            size="lg"
            className="px-4"
            disabled={pending}
            onClick={() => input.current?.click()}
          >
            {picture ? t("Change picture") : t("Upload picture")}
          </Button>
          {picture && (
            <Button
              variant="outline"
              size="lg"
              className="px-4"
              disabled={pending}
              onClick={() =>
                startTransition(async () => setState(await removePicture()))
              }
            >
              {t("Remove")}
            </Button>
          )}
        </div>
        {state.error ? (
          <p role="alert" className="mt-2 text-sm text-destructive">
            {state.error}
          </p>
        ) : (
          <p role="status" className="mt-2 text-sm text-muted-foreground">
            {pending
              ? t("Saving…")
              : t("Any photo works. The middle is cut out as a circle.")}
          </p>
        )}
      </div>
    </div>
  )
}
