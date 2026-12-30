import type { Permission } from "@/lib/api"

export const PERMISSIONS: { id: Permission; label: string; hint: string }[] = [
  {
    id: "console",
    label: "Console",
    hint: "See its output, send commands and use the shell. The shell can also read its files and passwords.",
  },
  { id: "power", label: "Power", hint: "Start, stop and restart it." },
  {
    id: "files",
    label: "Files",
    hint: "See, change and delete all of its files, also over SFTP.",
  },
  {
    id: "software",
    label: "Software",
    hint: "Change a Minecraft server's type and version, and install plugins, mods and modpacks.",
  },
  {
    id: "backups",
    label: "Backups",
    hint: "Make, download, restore and delete backups.",
  },
  {
    id: "schedules",
    label: "Schedules",
    hint: "Plan what they can also do themselves.",
  },
  {
    id: "databases",
    label: "Databases",
    hint: "Add and remove its databases, and see their passwords.",
  },
  { id: "activity", label: "Activity", hint: "See who did what with it." },
]
