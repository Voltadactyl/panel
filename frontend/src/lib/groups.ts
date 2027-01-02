/** Puts eggs under their groups by name, with those without one last. */
export function byGroup<T extends { group?: string | null }>(eggs: T[]) {
  const groups = new Map<string | null, T[]>()
  for (const egg of eggs) {
    const group = egg.group ?? null
    groups.set(group, [...(groups.get(group) ?? []), egg])
  }
  return [...groups].sort(([a], [b]) => {
    if (a === null) return 1
    return b === null ? -1 : a.localeCompare(b)
  })
}
