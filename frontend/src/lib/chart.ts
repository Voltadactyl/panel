/** The highest value of an axis from zero, so that half of it is also a round number. */
export function niceMax(value: number, unit: "bytes" | "number"): number {
  if (!(value > 0)) return unit === "bytes" ? 1024 : 2
  if (unit === "bytes") return 2 ** Math.ceil(Math.log2(value))
  const size = 10 ** Math.floor(Math.log10(value))
  const step = [1, 2, 4, 6, 8, 10].find((step) => step * size >= value) ?? 10
  return Math.max(2, step * size)
}

/**
 * Splits what was measured into lines, as positions and values. Nothing is measured while a
 * service is stopped, which leaves a gap.
 */
export function segments(values: (number | null)[]): [number, number][][] {
  const lines: [number, number][][] = []
  let last = -Infinity
  values.forEach((value, index) => {
    if (value === null) return
    // One missing moment is only a slow answer.
    if (index - last > 2) lines.push([])
    lines[lines.length - 1].push([index, value])
    last = index
  })
  return lines
}
