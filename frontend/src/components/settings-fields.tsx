import { Field, TextField } from "@/components/action-form"

/** How much of its node a service may use. */
export function LimitFields({
  memory,
  cpus,
}: {
  memory?: number | null
  cpus?: number | null
}) {
  return (
    <div className="grid gap-5 sm:grid-cols-2">
      <Field
        label="Memory limit in MB"
        name="memory_mb"
        type="number"
        min={64}
        placeholder="No limit"
        defaultValue={memory ? String(memory) : undefined}
        hint="1024 MB is 1 GB. A service that needs more is stopped and started again."
      />
      <Field
        label="CPU limit in cores"
        name="cpus"
        type="number"
        min={0.1}
        step={0.1}
        placeholder="No limit"
        defaultValue={cpus ? String(cpus) : undefined}
        hint="0.5 is half a core. A service that needs more gets slower."
      />
    </div>
  )
}

export function VariablesField({ defaultValue }: { defaultValue?: string }) {
  return (
    <TextField
      label="Environment variables"
      name="variables"
      rows={4}
      placeholder="NAME=value"
      defaultValue={defaultValue}
      hint="Optional, one per line"
    />
  )
}
