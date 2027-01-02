"use client"

import { useTranslate } from "@tolgee/react"
import { useCallback, useEffect, useState, useTransition } from "react"

import type { FormState } from "@/app/actions"
import { changePlayer, loadPlayers } from "@/app/actions"
import { ActionForm, Field } from "@/components/action-form"
import { Button } from "@/components/ui/button"
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
  DialogTrigger,
} from "@/components/ui/dialog"
import type { Player, PlayerAction, Players as Data, Result } from "@/lib/api"

/** Does something with the name and reason from a form. */
type Submit = (action: PlayerAction, form: FormData) => Promise<FormState>

/** Who's on a Minecraft server, and the lists of who may be and who may do what. */
export function Players({ id, isRunning }: { id: number; isRunning: boolean }) {
  const { t } = useTranslate()

  const [loaded, setLoaded] = useState<Result<Data>>()
  const [said, setSaid] = useState<{ answer?: string; error?: string }>()
  const [pending, startTransition] = useTransition()

  const load = useCallback(async () => setLoaded(await loadPlayers(id)), [id])

  useEffect(() => {
    let isOpen = true
    let timer: ReturnType<typeof setTimeout>
    async function keepLoading() {
      if (document.visibilityState === "visible") {
        const result = await loadPlayers(id)
        if (isOpen) setLoaded(result)
      }
      if (isOpen) timer = setTimeout(keepLoading, 10_000)
    }
    keepLoading()
    return () => {
      isOpen = false
      clearTimeout(timer)
    }
  }, [id, isRunning])

  if (!loaded) return <p className="text-muted-foreground">{t("Loading…")}</p>
  if (!loaded.ok) return <p role="alert">{loaded.error}</p>

  const { online, problem, whitelist_on, whitelist, operators, banned } =
    loaded.data
  const canAct = online !== null

  async function act(action: PlayerAction, player?: string) {
    setSaid(await changePlayer(id, action, player))
    await load()
  }
  const submit: Submit = async (action, form) => {
    const player = String(form.get("player"))
    const reason = String(form.get("reason") ?? "")
    const { answer, error } = await changePlayer(id, action, player, reason)
    // The form shows the error itself.
    setSaid({ answer })
    if (error) return { error, values: { player, reason } }
    await load()
    return { saved: true }
  }
  const has = (list: Player[], name: string) =>
    list.some((player) => player.name.toLowerCase() === name.toLowerCase())
  const button = (label: string, action: PlayerAction, player?: string) => (
    <Button
      variant="outline"
      disabled={pending || !canAct}
      aria-label={player && `${label}: ${player}`}
      onClick={() => startTransition(() => act(action, player))}
    >
      {label}
    </Button>
  )

  return (
    <>
      <section>
        <h2 className="text-xl font-bold">
          {online
            ? t("Online ({count} of {most})", {
                count: online.names.length,
                most: online.most,
              })
            : t("Online")}
        </h2>
        <p
          role="status"
          className="mt-1 mb-4 min-h-6 break-words text-muted-foreground"
        >
          {said?.answer &&
            t("The server said: {answer}", { answer: said.answer })}
          {said?.error && (
            <span className="text-destructive">{said.error}</span>
          )}
        </p>
        {!online && (
          <p>
            {isRunning
              ? problem
              : t(
                  "Start the server to see who's online and to change the lists below."
                )}
          </p>
        )}
        {online?.names.length === 0 && (
          <p className="border-t pt-4">{t("Nobody is playing right now.")}</p>
        )}
        {online && online.names.length > 0 && (
          <ul className="border-t">
            {online.names.map((name) => {
              const isOperator = has(operators, name)
              const isListed = has(whitelist, name)
              return (
                <Row
                  key={name}
                  name={name}
                  about={[
                    isOperator && t("Operator"),
                    isListed && t("On the whitelist"),
                  ]
                    .filter(Boolean)
                    .join(", ")}
                >
                  {isListed
                    ? button(
                        t("Take off whitelist"),
                        "remove_from_whitelist",
                        name
                      )
                    : button(t("Whitelist"), "add_to_whitelist", name)}
                  {isOperator
                    ? button(t("Remove operator"), "remove_operator", name)
                    : button(t("Make operator"), "make_operator", name)}
                  <WithReason action="kick" player={name} submit={submit} />
                  <WithReason action="ban" player={name} submit={submit} />
                </Row>
              )
            })}
          </ul>
        )}
      </section>

      <List
        title={t("Whitelist")}
        description={
          whitelist_on === null
            ? t("Only players on this list can join while it's on.")
            : whitelist_on
              ? t(
                  "It's on, so only players on this list and operators can join."
                )
              : t("It's off, so everyone who isn't banned can join.")
        }
        extra={
          whitelist_on === null
            ? null
            : whitelist_on
              ? button(t("Turn off"), "turn_off_whitelist")
              : button(t("Turn on"), "turn_on_whitelist")
        }
        players={whitelist}
        remove={(name) => button(t("Remove"), "remove_from_whitelist", name)}
        add={canAct && submit.bind(null, "add_to_whitelist")}
        addLabel={t("Add to whitelist")}
      />
      <List
        title={t("Operators")}
        description={t("They can use commands in the game.")}
        players={operators}
        remove={(name) => button(t("Remove"), "remove_operator", name)}
        add={canAct && submit.bind(null, "make_operator")}
        addLabel={t("Make operator")}
      />
      <List
        title={t("Banned")}
        description={t("They can't join.")}
        players={banned}
        remove={(name) => button(t("Unban"), "unban", name)}
        add={canAct && submit.bind(null, "ban")}
        addLabel={t("Ban")}
        hasReason
      />
    </>
  )
}

function Row({
  name,
  about,
  children,
}: {
  name: string
  about?: string | null
  children: React.ReactNode
}) {
  return (
    <li className="flex flex-wrap items-center justify-between gap-x-6 gap-y-2 border-b py-2.5">
      <span className="min-w-0">
        <span className="font-semibold break-all">{name}</span>
        {about && (
          <span className="block text-sm break-words text-muted-foreground">
            {about}
          </span>
        )}
      </span>
      <span className="flex flex-wrap gap-1.5">{children}</span>
    </li>
  )
}

/** A list that the server keeps, with a form to add someone. */
function List({
  title,
  description,
  extra,
  players,
  remove,
  add,
  addLabel,
  hasReason,
}: {
  title: string
  description: string
  extra?: React.ReactNode
  players: Player[]
  remove: (name: string) => React.ReactNode
  add: false | ((form: FormData) => Promise<FormState>)
  addLabel: string
  hasReason?: boolean
}) {
  const { t } = useTranslate()

  return (
    <section>
      <div className="flex flex-wrap items-start justify-between gap-4">
        <div>
          <h2 className="text-xl font-bold">{title}</h2>
          <p className="mt-1 text-muted-foreground">{description}</p>
        </div>
        {extra}
      </div>
      {players.length > 0 && (
        <ul className="mt-4 border-t">
          {players.map(({ name, reason }) => (
            <Row key={name} name={name} about={reason}>
              {remove(name)}
            </Row>
          ))}
        </ul>
      )}
      {add && (
        <ActionForm
          action={add}
          submitLabel={addLabel}
          className="mt-5 max-w-md"
        >
          <Field
            label={t("Player name")}
            name="player"
            required
            maxLength={21}
            autoComplete="off"
            autoCapitalize="none"
            spellCheck={false}
          />
          {hasReason && <Reason />}
        </ActionForm>
      )}
    </section>
  )
}

function Reason() {
  const { t } = useTranslate()

  return (
    <Field
      label={t("Reason")}
      name="reason"
      maxLength={200}
      autoComplete="off"
      hint={t("Optional, the player sees this")}
    />
  )
}

/** Asks for a reason before someone has to leave. */
function WithReason({
  action,
  player,
  submit,
}: {
  action: "kick" | "ban"
  player: string
  submit: Submit
}) {
  const { t } = useTranslate()

  const [open, setOpen] = useState(false)
  const label = action === "kick" ? t("Kick") : t("Ban")

  return (
    <Dialog open={open} onOpenChange={setOpen}>
      <DialogTrigger
        render={
          <Button
            variant={action === "ban" ? "destructive" : "outline"}
            aria-label={`${label}: ${player}`}
          />
        }
      >
        {label}
      </DialogTrigger>
      <DialogContent className="p-5 sm:max-w-md">
        <DialogHeader>
          <DialogTitle className="text-lg font-bold">
            {label} {player}
          </DialogTitle>
          <DialogDescription>
            {action === "kick"
              ? t("They have to leave, but can join again right away.")
              : t(
                  "They have to leave and can't join again until you unban them."
                )}
          </DialogDescription>
        </DialogHeader>
        <ActionForm
          action={submit.bind(null, action)}
          submitLabel={label}
          onSuccess={() => setOpen(false)}
        >
          <input type="hidden" name="player" value={player} />
          <Reason />
        </ActionForm>
      </DialogContent>
    </Dialog>
  )
}
