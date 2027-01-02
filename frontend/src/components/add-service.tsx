"use client"

import { useTranslate } from "@tolgee/react"
import {
  ArrowDown01Icon,
  ContainerIcon,
  DatabaseIcon,
  GameController03Icon,
  GithubIcon,
  Layers01Icon,
  PackageIcon,
} from "@hugeicons/core-free-icons"
import type { IconSvgElement } from "@hugeicons/react"
import Link from "next/link"

import { Icon } from "@/components/icon"
import { Button, buttonVariants } from "@/components/ui/button"
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu"
import type { Template } from "@/lib/api"
import { cn } from "@/lib/utils"

/** The buttons that add a service. Databases and apps open a menu of templates. */
export function AddService({ templates }: { templates: Template[] }) {
  const { t } = useTranslate()

  return (
    <div className="flex flex-wrap gap-2">
      <TemplateMenu
        label={t("Add database")}
        icon={DatabaseIcon}
        templates={templates.filter(({ kind }) => kind === "database")}
      />
      <TemplateMenu
        label={t("Add app")}
        icon={Layers01Icon}
        templates={templates.filter(({ kind }) => kind === "app")}
      />
      <TemplateMenu
        label={t("Add game server")}
        icon={GameController03Icon}
        templates={templates.filter(({ kind }) => kind === "game")}
      />
      <Link
        href="/admin/services/new/custom"
        className={cn(buttonVariants({ variant: "outline", size: "lg" }))}
      >
        <Icon icon={PackageIcon} />
        {t("Add Docker image")}
      </Link>
      <Link
        href="/admin/services/new/compose"
        className={cn(buttonVariants({ variant: "outline", size: "lg" }))}
      >
        <Icon icon={ContainerIcon} />
        {t("Add Docker Compose")}
      </Link>
      <Link
        href="/admin/services/new/github"
        className={cn(buttonVariants({ variant: "outline", size: "lg" }))}
      >
        <Icon icon={GithubIcon} />
        {t("Deploy from GitHub")}
      </Link>
    </div>
  )
}

function TemplateMenu({
  label,
  icon,
  templates,
}: {
  label: string
  icon: IconSvgElement
  templates: Template[]
}) {
  return (
    <DropdownMenu>
      <DropdownMenuTrigger render={<Button variant="outline" size="lg" />}>
        <Icon icon={icon} />
        {label}
        <Icon icon={ArrowDown01Icon} />
      </DropdownMenuTrigger>
      <DropdownMenuContent className="w-72 max-w-[calc(100vw-2rem)]">
        {templates.map(({ id, name, description }) => (
          <DropdownMenuItem
            key={id}
            className="cursor-pointer px-3 py-2"
            render={<Link href={`/admin/services/new/${id}`} />}
          >
            <span>
              <span className="block font-semibold">{name}</span>
              <span className="line-clamp-2 text-muted-foreground">
                {description}
              </span>
            </span>
          </DropdownMenuItem>
        ))}
      </DropdownMenuContent>
    </DropdownMenu>
  )
}
