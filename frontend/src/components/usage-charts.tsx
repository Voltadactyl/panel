"use client"

import { useTranslate } from "@tolgee/react"
import { useState } from "react"

import { LocalTime } from "@/components/local-time"
import type { UsageHistory } from "@/lib/api"
import { niceMax, segments } from "@/lib/chart"
import { formatBytes } from "@/lib/format"

type Point = UsageHistory["points"][number]
type Line = {
  name: string
  color: string
  read: (point: Point) => number | null
}
type Chart = {
  title: string
  unit: "bytes" | "number"
  format: (value: number) => string
  lines: Line[]
  limit?: number | null
}

const FIRST = "var(--chart-1)"
const SECOND = "var(--chart-2)"
const percent = (value: number) => `${Math.round(value)}%`
const speed = (value: number) => `${formatBytes(value)}/s`

/** What a service used, with one chart for each kind. Pointing at one shows that moment in all. */
export function UsageCharts({
  usage,
  memoryLimit,
  cpuLimit,
}: {
  usage: UsageHistory
  memoryLimit: number | null
  cpuLimit: number | null
}) {
  const { t } = useTranslate()

  const [active, setActive] = useState<number>()
  const hasPlayers = usage.points.some(({ players }) => players !== null)
  const charts: Chart[] = [
    {
      title: t("Processor"),
      unit: "number",
      format: percent,
      lines: [{ name: t("Processor"), color: FIRST, read: ({ cpu }) => cpu }],
      limit: cpuLimit && cpuLimit * 100,
    },
    {
      title: t("Memory"),
      unit: "bytes",
      format: formatBytes,
      lines: [
        { name: t("Memory"), color: FIRST, read: ({ memory }) => memory },
      ],
      limit: memoryLimit && memoryLimit * 1024 ** 2,
    },
    {
      title: t("Network"),
      unit: "bytes",
      format: speed,
      lines: [
        { name: t("Received"), color: FIRST, read: ({ received }) => received },
        { name: t("Sent"), color: SECOND, read: ({ sent }) => sent },
      ],
    },
  ]
  if (hasPlayers) {
    charts.push({
      title: t("Players"),
      unit: "number",
      format: String,
      lines: [
        { name: t("Players"), color: FIRST, read: ({ players }) => players },
      ],
    })
  }

  const slots: (Point | undefined)[] = Array(usage.count).fill(undefined)
  for (const point of usage.points) {
    slots[(point.at - usage.start) / usage.step] = point
  }
  const time = (index: number) => usage.start + index * usage.step

  return (
    <>
      <div className="grid gap-x-10 gap-y-10 md:grid-cols-2">
        {charts.map((chart) => (
          <Plot
            key={chart.title}
            chart={chart}
            slots={slots}
            time={time}
            isLive={usage.step === 60}
            active={active}
            setActive={setActive}
          />
        ))}
      </div>
      <details className="mt-10">
        <summary className="cursor-pointer font-medium">
          {t("Show the numbers")}
        </summary>
        <div className="mt-4 max-h-96 overflow-auto">
          <table className="w-full min-w-xl text-sm tabular-nums">
            <thead className="sticky top-0 bg-background text-left">
              <tr>
                <th className="py-2 pr-4">{t("Time")}</th>
                {charts.flatMap(({ lines }) =>
                  lines.map(({ name }) => (
                    <th key={name} className="py-2 pr-4 text-right">
                      {name}
                    </th>
                  ))
                )}
              </tr>
            </thead>
            <tbody>
              {usage.points.toReversed().map((point) => (
                <tr key={point.at} className="border-t">
                  <td className="py-1.5 pr-4 whitespace-nowrap">
                    <LocalTime at={point.at} />
                  </td>
                  {charts.flatMap(({ lines, format }) =>
                    lines.map(({ name, read }) => {
                      const value = read(point)
                      return (
                        <td key={name} className="py-1.5 pr-4 text-right">
                          {value === null ? "" : format(value)}
                        </td>
                      )
                    })
                  )}
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      </details>
    </>
  )
}

const HEIGHT = 100

function Plot({
  chart: { title, unit, format, lines, limit },
  slots,
  time,
  isLive,
  active,
  setActive,
}: {
  chart: Chart
  slots: (Point | undefined)[]
  time: (index: number) => number
  /** Whether each point is a minute, and not the average of a longer time. */
  isLive: boolean
  active?: number
  setActive: (index?: number) => void
}) {
  const { t } = useTranslate()

  const width = slots.length - 1
  const series = lines.map((line) => ({
    ...line,
    values: slots.map((point) => (point ? line.read(point) : null)),
  }))
  const highest = Math.max(
    limit ?? 0,
    ...series.flatMap(({ values }) => values.map((value) => value ?? 0))
  )
  const max = niceMax(highest, unit)
  const y = (value: number) => HEIGHT - (value / max) * HEIGHT
  const last = slots.findLastIndex((point) => point)
  // The minute that's still going on may not be measured yet.
  const isCurrent = last >= width - 2
  const shown = active ?? (isCurrent ? last : undefined)
  const path = (line: [number, number][]) =>
    line.map(([x, value]) => `${x},${y(value)}`).join(" L")

  function point(event: React.PointerEvent<HTMLDivElement>) {
    const box = event.currentTarget.getBoundingClientRect()
    const place = (event.clientX - box.left) / box.width
    setActive(Math.max(0, Math.min(width, Math.round(place * width))))
  }

  function press(event: React.KeyboardEvent) {
    const step = { ArrowLeft: -1, ArrowRight: 1 }[event.key]
    if (event.key === "Escape") setActive(undefined)
    if (!step) return
    event.preventDefault()
    setActive(Math.max(0, Math.min(width, (active ?? width) + step)))
  }

  return (
    <figure className="min-w-0">
      <figcaption className="mb-3 flex flex-wrap items-baseline justify-between gap-x-4">
        <span className="font-semibold">{title}</span>
        <span className="text-sm text-muted-foreground">
          {active === undefined ? (
            isCurrent ? (
              isLive ? (
                t("Now")
              ) : (
                t("Latest")
              )
            ) : (
              t("Not running")
            )
          ) : (
            <LocalTime at={time(active)} />
          )}
        </span>
        <span className="flex w-full flex-wrap gap-x-5">
          {series.map(({ name, color, values }) => {
            const value = shown === undefined ? null : values[shown]
            return (
              <span key={name} className="flex items-baseline gap-2">
                {series.length > 1 && (
                  <span
                    aria-hidden
                    className="h-0.5 w-3.5 self-center rounded-full"
                    style={{ background: color }}
                  />
                )}
                <span className="text-2xl font-semibold">
                  {value === null ? "–" : format(value)}
                </span>
                {series.length > 1 && (
                  <span className="text-sm text-muted-foreground">{name}</span>
                )}
              </span>
            )
          })}
        </span>
      </figcaption>

      <div className="flex gap-2">
        <div
          tabIndex={0}
          role="group"
          aria-label={t(
            "{title} over time. Use the arrow keys to see each moment.",
            { title }
          )}
          onPointerMove={point}
          onPointerDown={point}
          onPointerLeave={() => setActive(undefined)}
          onKeyDown={press}
          onBlur={() => setActive(undefined)}
          className="relative h-36 min-w-0 flex-1 cursor-crosshair touch-pan-y rounded-sm outline-none focus-visible:ring-3 focus-visible:ring-ring/50"
        >
          <svg
            aria-hidden
            viewBox={`0 0 ${width} ${HEIGHT}`}
            preserveAspectRatio="none"
            className="absolute inset-0 size-full overflow-visible"
          >
            {[0, max / 2, max].map((tick) => (
              <path
                key={tick}
                d={`M0 ${y(tick)}H${width}`}
                className="stroke-border"
                vectorEffect="non-scaling-stroke"
              />
            ))}
            {!!limit && (
              <path
                d={`M0 ${y(limit)}H${width}`}
                strokeWidth={1.5}
                strokeDasharray="6 4"
                className="stroke-muted-foreground"
                vectorEffect="non-scaling-stroke"
              />
            )}
            {active !== undefined && (
              <path
                d={`M${active} 0V${HEIGHT}`}
                className="stroke-muted-foreground"
                vectorEffect="non-scaling-stroke"
              />
            )}
            {series.map(({ name, color, values }) =>
              segments(values).map((line) => (
                <g key={`${name} ${line[0][0]}`}>
                  {series.length === 1 && (
                    <path
                      d={`M${line[0][0]},${HEIGHT} L${path(line)} L${line[line.length - 1][0]},${HEIGHT}Z`}
                      fill={color}
                      opacity={0.1}
                    />
                  )}
                  <path
                    // A single moment is a line without a length, which is drawn as a dot.
                    d={`M${path(line)}${line.length === 1 ? "h0" : ""}`}
                    fill="none"
                    stroke={color}
                    strokeWidth={line.length === 1 ? 4 : 2}
                    strokeLinecap="round"
                    strokeLinejoin="round"
                    vectorEffect="non-scaling-stroke"
                  />
                </g>
              ))
            )}
          </svg>
          {active !== undefined &&
            series.map(({ name, color, values }) => {
              const value = values[active]
              return (
                value !== null && (
                  <span
                    key={name}
                    className="pointer-events-none absolute size-3 -translate-1/2 rounded-full border-2 border-background"
                    style={{
                      background: color,
                      left: `${(active / width) * 100}%`,
                      top: `${y(value)}%`,
                    }}
                  />
                )
              )
            })}
        </div>
        <div
          aria-hidden
          className="relative w-16 shrink-0 text-xs text-muted-foreground tabular-nums"
        >
          {[0, max / 2, max].map((tick) => (
            <span
              key={tick}
              className="absolute -translate-y-1/2 whitespace-nowrap"
              style={{ top: `${y(tick)}%` }}
            >
              {format(tick)}
            </span>
          ))}
        </div>
      </div>
      <div className="mt-2 mr-18 flex justify-between text-xs text-muted-foreground">
        <LocalTime at={time(0)} />
        <LocalTime at={time(width)} />
      </div>
      {!!limit && (
        <p className="mt-1 flex items-center gap-2 text-xs text-muted-foreground">
          <span
            aria-hidden
            className="w-5 border-t-2 border-dashed border-muted-foreground"
          />
          {t("Limit: {limit}", { limit: format(limit) })}
        </p>
      )}
    </figure>
  )
}
