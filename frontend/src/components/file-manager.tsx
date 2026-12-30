"use client"

import {
  Delete02Icon,
  Download01Icon,
  File01Icon,
  FileAddIcon,
  Folder01Icon,
  FolderAddIcon,
  Link01Icon,
  MoreHorizontalIcon,
  PencilEdit02Icon,
  Upload01Icon,
} from "@hugeicons/core-free-icons"
import Link from "next/link"
import { usePathname, useRouter, useSearchParams } from "next/navigation"
import { Fragment, useEffect, useRef, useState } from "react"

import {
  listFiles,
  makeFolder,
  readFile,
  removeFile,
  renameFile,
  saveFile,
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
import type { Folder as Data } from "@/lib/api"
import { formatBytes } from "@/lib/format"
import { join, parent, trail } from "@/lib/paths"
import { cn } from "@/lib/utils"

type Entry = Data["entries"][number]
type Task =
  | { kind: "file" }
  | { kind: "folder" }
  | { kind: "rename"; entry: Entry }
  | { kind: "delete"; entry: Entry }
type Outcome = Promise<{ error?: string }>

/** The files of a service. The address says which folder or file is open. */
export function FileManager({ id }: { id: number }) {
  const query = useSearchParams()
  const path = query.get("path") ?? ""
  const file = query.get("file")

  return file ? (
    <Editor key={file} id={id} path={file} />
  ) : (
    <Folder key={path} id={id} path={path} />
  )
}

function Folder({ id, path }: { id: number; path: string }) {
  const base = usePathname()
  const [data, setData] = useState<Data>()
  const [error, setError] = useState<string>()
  const [version, setVersion] = useState(0)
  const [task, setTask] = useState<Task>()
  const [upload, setUpload] = useState<string>()
  const [dragging, setDragging] = useState(false)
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
      {!data ? (
        !error && <p className="text-muted-foreground">Loading files…</p>
      ) : data.entries.length === 0 ? (
        <p className="bg-muted px-6 py-10 text-muted-foreground">
          This folder is empty. Drop files here to upload them.
        </p>
      ) : (
        <Table className="table-fixed text-base">
          <TableHeader>
            <TableRow className="hover:bg-transparent">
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
          id={id}
          folder={data.path}
          task={task}
          close={() => setTask(undefined)}
          reload={reload}
        />
      )}
    </section>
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

/** Asks for a name, or if something should really be deleted. */
function TaskDialog({
  id,
  folder,
  task,
  close,
  reload,
}: {
  id: number
  folder: string
  task?: Task
  close: () => void
  reload: () => void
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
    const name = String(new FormData(event.currentTarget).get("name") ?? "")
    const path = join(folder, name.trim())
    let outcome: Outcome
    if (task.kind === "file") {
      // It's made once something is saved in it.
      dismiss()
      router.push(`${base}?${new URLSearchParams({ file: path })}`)
      return
    } else if (task.kind === "folder") {
      outcome = makeFolder(id, path)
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
    reload()
  }

  const text =
    task &&
    {
      file: { title: "New file", button: "Continue" },
      folder: { title: "New folder", button: "Add folder" },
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
                <Input
                  name="name"
                  aria-label="Name"
                  required
                  maxLength={1000}
                  autoFocus
                  autoComplete="off"
                  autoCapitalize="none"
                  spellCheck={false}
                  defaultValue={"entry" in task ? task.entry.name : undefined}
                />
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
