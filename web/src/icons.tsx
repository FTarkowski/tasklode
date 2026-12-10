import type { ReactNode } from 'react'

function Icon({ children }: { children: ReactNode }) {
  return (
    <svg
      width="16"
      height="16"
      viewBox="0 0 16 16"
      fill="none"
      stroke="currentColor"
      strokeWidth="1.5"
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden="true"
    >
      {children}
    </svg>
  )
}

export function ReloadIcon() {
  return <Icon><path d="M14 2.5v4h-4M14 6.5a6 6 0 1 0-.8 4.7" /></Icon>
}

export function EditIcon() {
  return <Icon><path d="m9.5 4 2.5 2.5M3 10.5 10.8 2.7a1.8 1.8 0 0 1 2.5 2.5L5.5 13 2 14l1-3.5Z" /></Icon>
}

export function AlertIcon() {
  return <Icon><circle cx="8" cy="8" r="6" /><path d="M8 5v3.5m0 2.5h.01" /></Icon>
}

export function ChevronDownIcon() {
  return <Icon><path d="m4.5 6.5 3.5 3.5 3.5-3.5" /></Icon>
}
