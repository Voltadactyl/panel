"use client"

import {
  Archive02Icon,
  ArchiveRestoreIcon,
  Delete02Icon,
  Download01Icon,
  File01Icon,
  FileAddIcon,
  Folder01Icon,
  FolderAddIcon,
  Link01Icon,
  MoreHorizontalIcon,
  PencilEdit02Icon,
  Search01Icon,
  Upload01Icon,
} from "@hugeicons/core-free-icons"
import Link from "next/link"
import { usePathname, useRouter, useSearchParams } from "next/navigation"
import { Fragment, useEffect, useRef, useState } from "react"

import {
  fetchFile,
  fileTask,
  listFiles,
  makeFolder,
  readFile,
  removeFile,
  renameFile,
  saveFile,
  searchFiles,
  unzipFile,
  zipFiles,
} from "@/app/actions"
import { Icon } from "@/components/icon"
import { LocalTime } from "@/components/local-time"
import { Button, buttonVariants } from "@/components/ui/button"
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogTitle,
} from "@/components/ui/dialog"
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu"
import { Input } from "@/components/ui/input"
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from "@/components/ui/table"
import type { Folder as Data, FoundFile } from "@/lib/api"
import { formatBytes } from "@/lib/format"
import { isArchive, join, parent, trail, withoutEnding } from "@/lib/paths"
import { cn } from "@/lib/utils"

type Entry = Data["entries"][number]
type Task =
  | { kind: "file" }
  | { kind: "folder" }
  | { kind: "rename"; entry: Entry }
  | { kind: "delete"; entry: Entry }
  | { kind: "link" }
  | { kind: "zip"; names: string[] }
  | { kind: "unzip"; entry: Entry }
type Outcome = Promise<{ error?: string }>

/** The files of a service. The address says which folder or file is open. */
export function FileManager({
  id,
  onWings = false,
}: {
  id: number
  /** Wings can't search, and packs files in its own way. */
  onWings?: boolean
}) {
  const query = useSearchParams()
  const path = query.get("path") ?? ""
  const file = query.get("file")

  return file ? (
    <Editor key={file} id={id} path={file} />
  ) : (
    <Folder key={path} id={id} path={path} onWings={onWings} />
  )
}

function Folder({
  id,
  path,
  onWings,
}: {
  id: number
  path: string
  onWings: boolean
}) {
  const base = usePathname()
  const [data, setData] = useState<Data>()
  const [error, setError] = useState<string>()
  const [version, setVersion] = useState(0)
  const [task, setTask] = useState<Task>()
  const [upload, setUpload] = useState<string>()
  const [dragging, setDragging] = useState(false)
  const [chosen, setChosen] = useState<string[]>([])
  const [work, setWork] = useState<string>()
  /** Goes up when the panel starts to work on something. */
  const [started, setStarted] = useState(0)
  const [search, setSearch] = useState<{ text: string; found?: FoundFile[] }>()
  const picker = useRef<HTMLInputElement>(null)

  useEffect(() => {
    let cancelled = false
    listFiles(id, path).then(
      (result) => {
        if (cancelled) return
        if (result.ok) setData(result.data)
        setError(result.ok ? undefined : result.error)
      },
      () => !cancelled && setError("Couldn't load the files. Try again.")
    )
    return () => {
      cancelled = true
    }
  }, [id, path, version])

  useEffect(() => {
    let timer: ReturnType<typeof setTimeout>
    let cancelled = false
    // Someone else may have started it, and how that went isn't for this page.
    let seen = started > 0
    async function look() {
      const result = await fileTask(id).catch(() => undefined)
      if (cancelled) return
      const task = result?.ok ? result.data : undefined
      if (result?.ok && (!task || task.is_done)) {
        setWork(undefined)
        if (!task || !seen) return
        setError(task.error ? `${task.text}: ${task.error}` : undefined)
        setVersion((version) => version + 1)
        return
      }
      if (task) {
        seen = true
        setWork(task.text)
      }
      timer = setTimeout(look, 1000)
    }
    look()
    return () => {
      cancelled = true
      clearTimeout(timer)
    }
  }, [id, started])

  async function find(text: string) {
    if (!data) return
    setError(undefined)
    if (!text) return setSearch(undefined)
    setSearch({ text })
    const result = await searchFiles(id, data.path, text).catch(() => ({
      ok: false as const,
      error: "The search didn't work. Try again.",
    }))
    setSearch(result.ok ? { text, found: result.data } : undefined)
    if (!result.ok) setError(result.error)
  }

  const names = data?.entries.map(({ name }) => name) ?? []
  // Something chosen can be gone by now.
  const picked = names.filter((name) => chosen.includes(name))
  const reload = () => setVersion((version) => version + 1)
  const at = (kind: "path" | "file", path: string) =>
    `${base}?${new URLSearchParams({ [kind]: path })}`

  async function send(files: File[]) {
    if (!data || upload) return
    const taken = files.filter((file) =>
      data.entries.some(({ name }) => name === file.name)
    )
    if (
      taken.length > 0 &&
      !confirm(`Replace ${taken.map(({ name }) => name).join(", ")}?`)
    ) {
      return
    }
    setError(undefined)
    for (const [index, file] of files.entries()) {
      const count = files.length > 1 ? ` (${index + 1} of ${files.length})` : ""
      const show = (percent: number) =>
        setUpload(`Uploading ${file.name}${count}: ${percent}%`)
      show(0)
      const failed = await uploadFile(
        id,
        join(data.path, file.name),
        file,
        show
      )
      if (failed) {
        setError(`${file.name}: ${failed}`)
        break
      }
    }
    setUpload(undefined)
    reload()
  }

  return (
    <section
      onDragOver={(event) => {
        if (!event.dataTransfer.types.includes("Files")) return
        event.preventDefault()
        setDragging(true)
      }}
      onDragLeave={() => setDragging(false)}
      onDrop={(event) => {
        event.preventDefault()
        setDragging(false)
        send([...event.dataTransfer.files])
      }}
      className={cn(dragging && "outline-3 outline-offset-8 outline-primary")}
    >
      <div className="mb-4 flex flex-wrap items-center justify-between gap-x-6 gap-y-3">
        <h2 className="text-xl font-bold">Files</h2>
        {data && (
          <div className="flex flex-wrap gap-2">
            <Button variant="outline" onClick={() => setTask({ kind: "file" })}>
              <Icon icon={FileAddIcon} />
              New file
            </Button>
            <Button
              variant="outline"
              onClick={() => setTask({ kind: "folder" })}
            >
              <Icon icon={FolderAddIcon} />
              New folder
            </Button>
            <Button variant="outline" onClick={() => setTask({ kind: "link" })}>
              <Icon icon={Link01Icon} />
              From a link
            </Button>
            <Button disabled={!!upload} onClick={() => picker.current?.click()}>
              <Icon icon={Upload01Icon} />
              Upload
            </Button>
            <input
              ref={picker}
              type="file"
              multiple
              hidden
              aria-label="Files to upload"
              onChange={({ target }) => {
                const files = [...(target.files ?? [])]
                // Otherwise the same file can't be chosen again.
                target.value = ""
                if (files.length > 0) send(files)
              }}
            />
          </div>
        )}
      </div>

      {data && <Trail data={data} href={(path) => at("path", path)} />}
      {data && (
        <SearchBar
          find={onWings ? undefined : find}
          pending={!!search && !search.found}
        >
          {picked.length > 0 && !search && (
            <Button
              variant="outline"
              onClick={() => setTask({ kind: "zip", names: picked })}
            >
              <Icon icon={Archive02Icon} />
              Zip {picked.length} selected
            </Button>
          )}
        </SearchBar>
      )}
      {error && (
        <p
          role="alert"
          className="my-4 border-l-4 border-destructive bg-muted p-4 break-words"
        >
          {error}
        </p>
      )}
      {upload && (
        <p role="status" className="my-4 bg-muted p-4 break-words">
          {upload}
        </p>
      )}
      {work && (
        <p role="status" className="my-4 bg-muted p-4 break-words">
          {work}…
        </p>
      )}
      {search ? (
        <Results
          search={search}
          folder={data?.path ?? ""}
          href={(found) =>
            at(found.kind === "folder" ? "path" : "file", found.path)
          }
        />
      ) : !data ? (
        !error && <p className="text-muted-foreground">Loading files…</p>
      ) : data.entries.length === 0 ? (
        <p className="bg-muted px-6 py-10 text-muted-foreground">
          This folder is empty. Drop files here to upload them.
        </p>
      ) : (
        <Table className="table-fixed text-base">
          <TableHeader>
            <TableRow className="hover:bg-transparent">
              <TableHead className="w-9 pl-0">
                <Check
                  label="Select everything"
                  checked={picked.length === names.length}
                  onChange={(checked) => setChosen(checked ? names : [])}
                />
              </TableHead>
              <TableHead className="pl-0">Name</TableHead>
              <TableHead className="w-24 text-right">Size</TableHead>
              <TableHead className="hidden w-44 sm:table-cell">
                Changed
              </TableHead>
              <TableHead className="w-12 pr-0">
                <span className="sr-only">Actions</span>
              </TableHead>
            </TableRow>
          </TableHeader>
          <TableBody>
            {data.entries.map((entry) => {
              const full = join(data.path, entry.name)
              const icon = {
                folder: Folder01Icon,
                link: Link01Icon,
                file: File01Icon,
                other: File01Icon,
              }[entry.kind]
              return (
                <TableRow key={entry.name} className="hover:bg-transparent">
                  <TableCell className="pl-0">
                    <Check
                      label={`Select ${entry.name}`}
                      checked={picked.includes(entry.name)}
                      onChange={(checked) =>
                        setChosen(
                          checked
                            ? [...picked, entry.name]
                            : picked.filter((name) => name !== entry.name)
                        )
                      }
                    />
                  </TableCell>
                  <TableCell className="py-2.5 pl-0 whitespace-normal">
                    <span className="flex items-center gap-2.5">
                      <Icon
                        icon={icon}
                        className={cn(
                          "size-5 shrink-0",
                          entry.kind === "folder"
                            ? "text-primary"
                            : "text-muted-foreground"
                        )}
                      />
                      <Link
                        href={at(
                          entry.kind === "folder" ? "path" : "file",
                          full
                        )}
                        prefetch={false}
                        className="min-w-0 rounded-sm font-medium break-all underline-offset-4 outline-none hover:underline focus-visible:ring-3 focus-visible:ring-ring/50"
                      >
                        {entry.name}
                      </Link>
                    </span>
                  </TableCell>
                  <TableCell className="text-right text-muted-foreground">
                    {entry.kind === "file" && formatBytes(entry.size)}
                  </TableCell>
                  <TableCell className="hidden text-muted-foreground sm:table-cell">
                    <LocalTime at={entry.modified} />
                  </TableCell>
                  <TableCell className="pr-0 text-right">
                    <Actions
                      entry={entry}
                      download={downloadUrl(id, full)}
                      choose={setTask}
                    />
                  </TableCell>
                </TableRow>
              )
            })}
          </TableBody>
        </Table>
      )}
      {data && (
        <TaskDialog
          onWings={onWings}
          id={id}
          folder={data.path}
          task={task}
          close={() => setTask(undefined)}
          reload={reload}
          follow={() => {
            setChosen([])
            setStarted((started) => started + 1)
          }}
        />
      )}
    </section>
  )
}

function Check({
  label,
  checked,
  onChange,
}: {
  label: string
  checked: boolean
  onChange: (checked: boolean) => void
}) {
  return (
    <input
      type="checkbox"
      aria-label={label}
      checked={checked}
      onChange={({ target }) => onChange(target.checked)}
      className="block size-4 accent-primary"
    />
  )
}

function SearchBar({
  find,
  pending,
  children,
}: {
  /** Left out if searching isn't possible. */
  find?: (text: string) => void
  pending: boolean
  children: React.ReactNode
}) {
  return (
    <div className="mb-3 flex flex-wrap items-center gap-2">
      {find && (
        <form
          role="search"
          onSubmit={(event) => {
            event.preventDefault()
            const text = new FormData(event.currentTarget).get("text")
            find(String(text ?? "").trim())
          }}
          className="flex w-full max-w-md gap-2"
        >
          <Input
            name="text"
            type="search"
            aria-label="Search in this folder"
            placeholder="Search names and text in this folder"
            minLength={2}
            maxLength={60}
            autoComplete="off"
            autoCapitalize="none"
            spellCheck={false}
            // Clearing it brings the folder back.
            onChange={({ target }) => !target.value && find("")}
          />
          <Button type="submit" variant="outline" disabled={pending}>
            <Icon icon={Search01Icon} />
            {pending ? "Searching…" : "Search"}
          </Button>
        </form>
      )}
      {children}
    </div>
  )
}

function Results({
  search: { text, found },
  folder,
  href,
}: {
  search: { text: string; found?: FoundFile[] }
  folder: string
  href: (found: FoundFile) => string
}) {
  if (!found) return <p className="text-muted-foreground">Searching…</p>
  if (found.length === 0) {
    return (
      <p className="bg-muted px-6 py-10 break-words text-muted-foreground">
        Nothing in this folder has “{text}” in it.
      </p>
    )
  }
  return (
    <ul aria-label="Search results" className="divide-y border-y">
      {found.map((one) => (
        <li key={`${one.path} ${one.line}`} className="py-2.5">
          <span className="flex items-center gap-2.5">
            <Icon
              icon={one.kind === "folder" ? Folder01Icon : File01Icon}
              className="size-5 shrink-0 text-muted-foreground"
            />
            <Link
              href={href(one)}
              prefetch={false}
              className="min-w-0 rounded-sm font-medium break-all underline-offset-4 outline-none hover:underline focus-visible:ring-3 focus-visible:ring-ring/50"
            >
              {one.path.slice(folder.length + 1)}
            </Link>
          </span>
          {one.line !== null && (
            <p className="mt-1 pl-7.5 text-sm break-all text-muted-foreground">
              Line {one.line}: <span className="font-mono">{one.text}</span>
            </p>
          )}
        </li>
      ))}
    </ul>
  )
}

function Trail({ data, href }: { data: Data; href: (path: string) => string }) {
  const steps = trail(data.path, data.folders)
  const others = data.folders.filter((folder) => folder !== steps[0].path)
  const link =
    "rounded-sm font-medium break-all underline underline-offset-4 outline-none focus-visible:ring-3 focus-visible:ring-ring/50"

  return (
    <div className="mb-3 flex flex-wrap justify-between gap-x-6 gap-y-1">
      <nav aria-label="Folder" className="flex flex-wrap gap-x-1.5">
        {steps.map((step, index) =>
          index === steps.length - 1 ? (
            <span key={step.path} aria-current="page" className="break-all">
              {step.name}
            </span>
          ) : (
            <Fragment key={step.path}>
              <Link href={href(step.path)} prefetch={false} className={link}>
                {step.name}
              </Link>
              <span aria-hidden className="text-muted-foreground">
                /
              </span>
            </Fragment>
          )
        )}
      </nav>
      {others.length > 0 && (
        <p className="flex flex-wrap gap-x-3 text-muted-foreground">
          Other folders
          {others.map((folder) => (
            <Link
              key={folder}
              href={href(folder)}
              prefetch={false}
              className={link}
            >
              {folder}
            </Link>
          ))}
        </p>
      )}
    </div>
  )
}

function Actions({
  entry,
  download,
  choose,
}: {
  entry: Entry
  download: string
  choose: (task: Task) => void
}) {
  const item = "cursor-pointer gap-2 px-2.5 py-1.5"
  return (
    <DropdownMenu>
      <DropdownMenuTrigger
        render={
          <Button
            variant="ghost"
            size="icon"
            aria-label={`Actions for ${entry.name}`}
          />
        }
      >
        <Icon icon={MoreHorizontalIcon} />
      </DropdownMenuTrigger>
      <DropdownMenuContent align="end" className="w-40">
        {(entry.kind === "file" || entry.kind === "link") && (
          <DropdownMenuItem
            className={item}
            render={<a href={download} download />}
          >
            <Icon icon={Download01Icon} />
            Download
          </DropdownMenuItem>
        )}
        <DropdownMenuItem
          className={item}
          onClick={() => choose({ kind: "zip", names: [entry.name] })}
        >
          <Icon icon={Archive02Icon} />
          Zip
        </DropdownMenuItem>
        {entry.kind === "file" && isArchive(entry.name) && (
          <DropdownMenuItem
            className={item}
            onClick={() => choose({ kind: "unzip", entry })}
          >
            <Icon icon={ArchiveRestoreIcon} />
            Unpack
          </DropdownMenuItem>
        )}
        <DropdownMenuItem
          className={item}
          onClick={() => choose({ kind: "rename", entry })}
        >
          <Icon icon={PencilEdit02Icon} />
          Rename or move
        </DropdownMenuItem>
        <DropdownMenuItem
          variant="destructive"
          className={item}
          onClick={() => choose({ kind: "delete", entry })}
        >
          <Icon icon={Delete02Icon} />
          Delete
        </DropdownMenuItem>
      </DropdownMenuContent>
    </DropdownMenu>
  )
}

function suggestion(task: Task, onWings: boolean): string | undefined {
  if (task.kind === "zip") {
    const name = task.names.length === 1 ? task.names[0] : "files"
    return `${name}.${onWings ? "tar.gz" : "zip"}`
  }
  if (task.kind === "unzip") return withoutEnding(task.entry.name)
  return "entry" in task ? task.entry.name : undefined
}

/** Asks for a name, or if something should really be deleted. */
function TaskDialog({
  id,
  folder,
  task,
  onWings,
  close,
  reload,
  follow,
}: {
  id: number
  folder: string
  task?: Task
  onWings: boolean
  close: () => void
  reload: () => void
  /** Shows how the work that just started goes. */
  follow: () => void
}) {
  const router = useRouter()
  const base = usePathname()
  const [error, setError] = useState<string>()
  const [pending, setPending] = useState(false)

  function dismiss() {
    setError(undefined)
    close()
  }

  async function submit(event: React.FormEvent<HTMLFormElement>) {
    event.preventDefault()
    if (!task || pending) return
    const form = new FormData(event.currentTarget)
    const name = String(form.get("name") ?? "")
    const path = join(folder, name.trim())
    let outcome: Outcome
    if (task.kind === "file") {
      // It's made once something is saved in it.
      dismiss()
      router.push(`${base}?${new URLSearchParams({ file: path })}`)
      return
    } else if (task.kind === "folder") {
      outcome = makeFolder(id, path)
    } else if (task.kind === "link") {
      outcome = fetchFile(id, String(form.get("url")), folder, name)
    } else if (task.kind === "zip") {
      outcome = zipFiles(id, folder, task.names, name)
    } else if (task.kind === "unzip") {
      const to = name.trim() ? path : folder
      outcome = unzipFile(id, join(folder, task.entry.name), to)
    } else if (task.kind === "rename") {
      outcome = renameFile(id, join(folder, task.entry.name), path)
    } else {
      outcome = removeFile(id, join(folder, task.entry.name))
    }
    setPending(true)
    const { error } = await outcome.catch(() => ({
      error: "That didn't work. Try again.",
    }))
    setPending(false)
    setError(error)
    if (error) return
    dismiss()
    if (["link", "zip", "unzip"].includes(task.kind)) follow()
    else reload()
  }

  const text =
    task &&
    {
      file: { title: "New file", button: "Continue" },
      folder: { title: "New folder", button: "Add folder" },
      link: { title: "Download from a link", button: "Download" },
      zip: {
        title:
          "names" in task && task.names.length === 1
            ? `Zip ${task.names[0]}`
            : "Zip the selected files",
        button: "Zip",
      },
      unzip: {
        title: `Unpack ${"entry" in task ? task.entry.name : ""}`,
        button: "Unpack",
      },
      rename: { title: "Rename or move", button: "Save" },
      delete: {
        title: `Delete ${"entry" in task ? task.entry.name : ""}?`,
        button: "Delete",
      },
    }[task.kind]

  return (
    <Dialog open={!!task} onOpenChange={(open) => !open && dismiss()}>
      <DialogContent>
        {task && text && (
          <form onSubmit={submit} className="grid gap-4">
            <DialogTitle className="pr-8 break-all">{text.title}</DialogTitle>
            {task.kind === "delete" ? (
              <DialogDescription>
                {task.entry.kind === "folder"
                  ? "This permanently deletes the folder with everything in it."
                  : "This can't be undone."}
              </DialogDescription>
            ) : (
              <>
                {task.kind === "link" && (
                  <Input
                    name="url"
                    type="url"
                    aria-label="Link"
                    placeholder="https://example.com/world.zip"
                    required
                    maxLength={4000}
                    autoFocus
                    autoComplete="off"
                  />
                )}
                <Input
                  key={task.kind}
                  name="name"
                  aria-label={task.kind === "unzip" ? "Folder" : "Name"}
                  placeholder={
                    task.kind === "link" ? "Name (optional)" : undefined
                  }
                  required={task.kind !== "link" && task.kind !== "unzip"}
                  maxLength={1000}
                  autoFocus={task.kind !== "link"}
                  autoComplete="off"
                  autoCapitalize="none"
                  spellCheck={false}
                  defaultValue={suggestion(task, onWings)}
                />
                {task.kind === "link" && (
                  <DialogDescription>
                    The server downloads it straight into this folder.
                  </DialogDescription>
                )}
                {task.kind === "unzip" && (
                  <DialogDescription>
                    The folder to unpack it into. Leave this empty to use the
                    folder it&apos;s in. Files with the same name are replaced.
                  </DialogDescription>
                )}
                {task.kind === "rename" && (
                  <DialogDescription>
                    To move it, type the full path, such as{" "}
                    {join(folder, "backups")}/{task.entry.name}.
                  </DialogDescription>
                )}
              </>
            )}
            {error && (
              <p role="alert" className="text-destructive">
                {error}
              </p>
            )}
            <div className="flex justify-end gap-2">
              <Button type="button" variant="outline" onClick={dismiss}>
                Cancel
              </Button>
              <Button
                type="submit"
                variant={task.kind === "delete" ? "destructive" : "default"}
                disabled={pending}
              >
                {pending ? "One moment…" : text.button}
              </Button>
            </div>
          </form>
        )}
      </DialogContent>
    </Dialog>
  )
}

function Editor({ id, path }: { id: number; path: string }) {
  const base = usePathname()
  const [saved, setSaved] = useState<string>()
  const [text, setText] = useState("")
  const [isNew, setNew] = useState(false)
  const [error, setError] = useState<string>()
  const [pending, setPending] = useState(false)
  const changed = saved !== undefined && (text !== saved || isNew)

  useEffect(() => {
    let cancelled = false
    readFile(id, path).then(
      (result) => {
        if (cancelled) return
        const missing = !result.ok && result.status === 404
        if (!result.ok && !missing) return setError(result.error)
        const text = result.ok ? result.data.text : ""
        setNew(missing)
        setSaved(text)
        setText(text)
      },
      () => !cancelled && setError("Couldn't load the file. Try again.")
    )
    return () => {
      cancelled = true
    }
  }, [id, path])

  useEffect(() => {
    if (!changed) return
    const warn = (event: BeforeUnloadEvent) => event.preventDefault()
    addEventListener("beforeunload", warn)
    return () => removeEventListener("beforeunload", warn)
  }, [changed])

  async function save() {
    if (saved === undefined || pending) return
    setPending(true)
    const sent = text
    const { error } = await saveFile(id, path, sent).catch(() => ({
      error: "Couldn't save the file. Try again.",
    }))
    setPending(false)
    setError(error)
    if (error) return
    setSaved(sent)
    setNew(false)
  }

  return (
    <section>
      <div className="mb-4 flex flex-wrap items-center justify-between gap-x-6 gap-y-3">
        <div className="min-w-0">
          <h2 className="text-xl font-bold break-all">
            {path.split("/").at(-1)}
          </h2>
          <p className="text-sm break-all text-muted-foreground">
            {path}
            {isNew ? " (new)" : ""}
          </p>
        </div>
        <div className="flex flex-wrap items-center gap-2">
          <span role="status" className="mr-2 text-sm text-muted-foreground">
            {saved !== undefined && (changed ? "Not saved yet" : "Saved")}
          </span>
          <Link
            href={`${base}?${new URLSearchParams({ path: parent(path) })}`}
            onNavigate={(event) => {
              if (changed && !confirm("Leave without saving?")) {
                event.preventDefault()
              }
            }}
            className={cn(buttonVariants({ variant: "outline" }))}
          >
            Back to files
          </Link>
          {!isNew && (
            <a
              href={downloadUrl(id, path)}
              download
              className={cn(buttonVariants({ variant: "outline" }))}
            >
              <Icon icon={Download01Icon} />
              Download
            </a>
          )}
          <Button disabled={!changed || pending} onClick={save}>
            {pending ? "Saving…" : "Save"}
          </Button>
        </div>
      </div>
      {error && (
        <p
          role="alert"
          className="mb-4 border-l-4 border-destructive bg-muted p-4 break-words"
        >
          {error}
        </p>
      )}
      {saved === undefined ? (
        !error && <p className="text-muted-foreground">Loading file…</p>
      ) : (
        <textarea
          aria-label={`Text of ${path}`}
          value={text}
          onChange={({ target }) => setText(target.value)}
          onKeyDown={(event) => {
            if ((event.ctrlKey || event.metaKey) && event.key === "s") {
              event.preventDefault()
              save()
            }
          }}
          wrap="off"
          spellCheck={false}
          autoCapitalize="none"
          autoComplete="off"
          className="block h-[60vh] min-h-80 w-full resize-y rounded-md bg-ink p-4 font-mono text-sm leading-relaxed text-bone outline-none focus-visible:ring-3 focus-visible:ring-ring"
        />
      )}
    </section>
  )
}

function downloadUrl(id: number, path: string) {
  return `/files/${id}?${new URLSearchParams({ path })}`
}

/** Sends one file, and says what went wrong if it didn't work. */
function uploadFile(
  id: number,
  path: string,
  file: File,
  progress: (percent: number) => void
): Promise<string | undefined> {
  return new Promise((resolve) => {
    // Unlike fetch, this tells how much is already sent.
    const request = new XMLHttpRequest()
    request.open("POST", downloadUrl(id, path))
    request.setRequestHeader("Content-Type", "application/octet-stream")
    request.responseType = "json"
    request.upload.onprogress = ({ loaded, total }) =>
      progress(total ? Math.floor((loaded / total) * 100) : 100)
    request.onload = () =>
      resolve(
        request.status < 400
          ? undefined
          : (request.response?.error ?? "The upload failed.")
      )
    request.onerror = () => resolve("The upload was cut short.")
    request.send(file)
  })
}
