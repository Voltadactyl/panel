/** Adds a name or a longer path to a folder. A path that starts with a slash stays as it is. */
export function join(folder: string, name: string): string {
  return name.startsWith("/") ? name : `${folder.replace(/\/$/, "")}/${name}`
}

export function parent(path: string): string {
  return path.slice(0, path.lastIndexOf("/")) || "/"
}

/** The data folder that a path is in, and the steps from there. */
export function trail(
  path: string,
  folders: string[]
): { name: string; path: string }[] {
  const root =
    folders
      .filter((folder) => path === folder || path.startsWith(`${folder}/`))
      .sort((a, b) => b.length - a.length)[0] ?? path
  const steps = [{ name: root, path: root }]
  for (const name of path.slice(root.length).split("/").filter(Boolean)) {
    steps.push({ name, path: join(steps[steps.length - 1].path, name) })
  }
  return steps
}
