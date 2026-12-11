import { useId } from 'react'
import type { ReactNode } from 'react'
import { ChevronDownIcon } from './icons.tsx'

export default function AssigneePicker({ value, children }: { value?: string; children: ReactNode }) {
  const id = useId()

  return (
    <>
      <button className="assignee-trigger" type="button" popoverTarget={id}
        aria-label={value ? `Assignees: ${value}` : 'Select assignees'}>
        <span>{value ?? 'Select assignees'}</span>
        <ChevronDownIcon />
      </button>
      <div id={id} className="assignee-options assignee-picker" popover="auto" role="group" aria-label="Assignees">
        {children}
      </div>
    </>
  )
}
