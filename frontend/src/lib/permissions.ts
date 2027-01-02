import type { Permission } from "@/lib/api"
import { message } from "@/lib/i18n"

export const PERMISSIONS: { id: Permission; label: string; hint: string }[] = [
  {
    id: "console",
    label: message("Console"),
    hint: message(
      "See its output, send commands and use the shell. The shell can also read its files and passwords."
    ),
  },
  {
    id: "power",
    label: message("Power"),
    hint: message("Start, stop and restart it."),
  },
  {
    id: "files",
    label: message("Files"),
    hint: message("See, change and delete all of its files, also over SFTP."),
  },
  {
    id: "software",
    label: message("Software"),
    hint: message(
      "Change a Minecraft server's type and version, and install plugins, mods and modpacks."
    ),
  },
  {
    id: "backups",
    label: message("Backups"),
    hint: message("Make, download, restore and delete backups."),
  },
  {
    id: "schedules",
    label: message("Schedules"),
    hint: message("Plan what they can also do themselves."),
  },
  {
    id: "databases",
    label: message("Databases"),
    hint: message("Add and remove its databases, and see their passwords."),
  },
  {
    id: "activity",
    label: message("Activity"),
    hint: message("See who did what with it."),
  },
]
