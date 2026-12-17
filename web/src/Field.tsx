import { useId } from 'react'
import type { ReactNode } from 'react'

export default function Field({ className = 'editor-field', label, children }: {
  className?: string
  label: ReactNode
  children: (id: string) => ReactNode
}) {
  const id = useId()
  return (
    <div className={className}>
      <label className="field-label" htmlFor={id}>{label}</label>
      {children(id)}
    </div>
  )
}
