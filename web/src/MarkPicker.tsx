import { useId, useRef, useState } from 'react'
import type { KeyboardEvent, ReactNode } from 'react'
import { nextMarkIndex } from './markPicker.ts'
import { ChevronDownIcon } from './icons.tsx'

export default function MarkPicker({ triggerId, label, value, options, onChange }: {
  triggerId: string
  label: string
  value: string
  options: { value: string; label: string; mark: ReactNode }[]
  onChange: (value: string) => void
}) {
  const id = useId()
  const trigger = useRef<HTMLButtonElement>(null)
  const list = useRef<HTMLDivElement>(null)
  const [open, setOpen] = useState(false)
  const current = options.findIndex((option) => option.value === value)

  function focusOption(index: number) {
    const option = list.current?.querySelectorAll<HTMLButtonElement>('[role="option"]')[index]
    option?.focus({ preventScroll: true })
    option?.scrollIntoView({ block: 'nearest' })
  }

  function close() {
    list.current?.hidePopover()
    trigger.current?.focus({ preventScroll: true })
  }

  function navigate(event: KeyboardEvent<HTMLDivElement>) {
    if (event.key === 'Escape' || event.key === 'Tab') {
      if (event.key === 'Escape') {
        event.preventDefault()
        event.stopPropagation()
      }
      close()
      return
    }

    if (event.altKey || event.ctrlKey || event.metaKey) return
    const index = Number((event.target as HTMLElement).dataset.index ?? current)
    const next = nextMarkIndex(options.map((option) => option.label), index, event.key)
    if (next < 0) return
    event.preventDefault()
    focusOption(next)
  }

  return (
    <>
      <button id={triggerId} ref={trigger} className="assignee-trigger" type="button" popoverTarget={id}
        aria-label={label} aria-describedby={`${id}-value`} aria-haspopup="listbox" aria-controls={id} aria-expanded={open}
        onKeyDown={(event) => {
          if (open || (event.key !== 'ArrowDown' && event.key !== 'ArrowUp')) return
          event.preventDefault()
          event.currentTarget.click()
        }}>
        <span id={`${id}-value`} className="mark-trigger-value">{options[current]?.mark}</span>
        <ChevronDownIcon />
      </button>
      <div ref={list} id={id} className="assignee-options assignee-picker mark-options" popover="auto"
        role="listbox" aria-label={label} onKeyDown={navigate}
        onToggle={(event) => {
          const expanded = event.newState === 'open'
          setOpen(expanded)
          if (expanded) focusOption(Math.max(0, current))
        }}>
        {options.map((option, index) => (
          <button key={option.value} type="button" role="option" tabIndex={-1}
            data-index={index} aria-selected={value === option.value}
            onClick={() => {
              close()
              onChange(option.value)
            }}>
            {option.mark}
          </button>
        ))}
      </div>
    </>
  )
}
