"use client"

import { T, useTranslate } from "@tolgee/react"
import { useState } from "react"

import { Command } from "@/components/command"
import { Button } from "@/components/ui/button"
import type { WingsSetup } from "@/lib/api"

const KINDS = [
  {
    name: "Pterodactyl",
    folder: "/etc/pterodactyl",
    run: [
      "-v /var/lib/pterodactyl:/var/lib/pterodactyl",
      "-v /var/log/pterodactyl:/var/log/pterodactyl",
      "-v /tmp/pterodactyl:/tmp/pterodactyl",
      "-v /run/wings:/run/wings",
      "-e WINGS_USERNAME=pterodactyl",
    ],
    image: "ghcr.io/pterodactyl/wings:latest",
  },
  {
    name: "Calagopus",
    folder: "/etc/calagopus-wings",
    run: [
      "--pid host --cgroupns host",
      "-v /var/lib/calagopus-wings:/var/lib/calagopus-wings",
      "-v /var/log/calagopus-wings:/var/log/calagopus-wings",
      "-e WINGS_USERNAME=calagopus",
    ],
    image: "ghcr.io/calagopus/wings:latest",
  },
]

/** The commands to install one of the two kinds of Wings on a node. */
export function WingsInstall({ setup }: { setup: WingsSetup }) {
  const { t } = useTranslate()

  const [chosen, setChosen] = useState(0)
  const kind = KINDS[chosen]
  const hasOwnTls = setup.config.includes("    enabled: true")
  const run = [
    "docker run -d --name wings --restart always --network host",
    "-v /var/run/docker.sock:/var/run/docker.sock",
    "-v /var/lib/docker/containers:/var/lib/docker/containers",
    `-v ${kind.folder}:${kind.folder}`,
    ...kind.run,
    "-e TZ=UTC -e WINGS_UID=988 -e WINGS_GID=988",
    ...(hasOwnTls ? ["-v /etc/letsencrypt:/etc/letsencrypt:ro"] : []),
    kind.image,
  ].join(" \\\n  ")

  return (
    <div className="max-w-2xl">
      <div
        role="group"
        aria-label={t("Which Wings")}
        className="mb-6 flex gap-2"
      >
        {KINDS.map(({ name }, index) => (
          <Button
            key={name}
            variant={index === chosen ? "default" : "outline"}
            aria-pressed={index === chosen}
            onClick={() => setChosen(index)}
          >
            {name}
          </Button>
        ))}
      </div>
      <ol className="grid grid-cols-1 gap-8">
        <li>
          <p className="mb-3">
            <T
              keyName={
                "<b>1. Install Docker.</b> Skip this if the server already has it."
              }
              params={{ b: <span className="font-semibold" /> }}
            />
          </p>
          <Command
            label={t("install Docker")}
            text="curl -fsSL https://get.docker.com | sh"
          />
        </li>
        {hasOwnTls && (
          <li>
            <p className="mb-3">
              <T
                keyName={
                  "<b>Get a certificate.</b> Wings needs one for {host}. This uses port 80 for a moment."
                }
                params={{
                  host: setup.host,
                  b: <span className="font-semibold" />,
                }}
              />
            </p>
            <Command
              label={t("get a certificate")}
              text={`apt install -y certbot && certbot certonly --standalone -d ${setup.host}`}
            />
          </li>
        )}
        <li>
          <p className="mb-3">
            <T
              keyName={
                "<b>2. Write its config.</b> It has the secret token of this node, so don't share it."
              }
              params={{ b: <span className="font-semibold" /> }}
            />
          </p>
          <Command
            label={t("write the config")}
            text={`mkdir -p ${kind.folder} && cat > ${kind.folder}/config.yml <<'END'\n${setup.config}END`}
          />
        </li>
        <li>
          <p className="mb-3">
            <T
              keyName={
                "<b>3. Start Wings.</b> The node is online here a few seconds later."
              }
              params={{ b: <span className="font-semibold" /> }}
            />
          </p>
          <Command label={t("start Wings")} text={run} />
        </li>
      </ol>
      {!setup.is_encrypted && (
        <p className="mt-8 border-l-4 border-destructive bg-muted p-4">
          {t(
            "The node and the panel don't both use HTTPS, so others on the way could read passwords and the token. Only do this on a private network or for a test."
          )}
        </p>
      )}
    </div>
  )
}
