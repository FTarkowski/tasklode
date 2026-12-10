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

export function LockIcon({ locked }: { locked: boolean }) {
  return (
    <Icon>
      <rect x="3" y="7" width="10" height="7" rx="1" />
      <path d={locked ? 'M5.5 7V4.5a2.5 2.5 0 0 1 5 0V7' : 'M5.5 7V4.5a2.5 2.5 0 0 1 4.7-1.2'} />
    </Icon>
  )
}

export function MoreIcon() {
  return <Icon><path d="M3 8h.01M8 8h.01M13 8h.01" strokeWidth="2.5" /></Icon>
}

export function PlusIcon() {
  return <Icon><path d="M3.5 8h9M8 3.5v9" /></Icon>
}

export function SearchIcon() {
  return <Icon><circle cx="7" cy="7" r="4" /><path d="m10 10 3 3" /></Icon>
}

export function AlertIcon() {
  return <Icon><circle cx="8" cy="8" r="6" /><path d="M8 5v3.5m0 2.5h.01" /></Icon>
}

export function ChevronDownIcon() {
  return <Icon><path d="m4.5 6.5 3.5 3.5 3.5-3.5" /></Icon>
}

export function CloseIcon() {
  return <Icon><path d="m4 4 8 8m0-8-8 8" /></Icon>
}
