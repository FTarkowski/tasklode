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

export function SettingsIcon() {
  return (
    <Icon>
      <path d="M6.5 2h3l.4 1.6 1.3.8 1.6-.5 1.5 2.6-1.2 1.1v1.5l1.2 1.1-1.5 2.6-1.6-.5-1.3.8-.4 1.6h-3l-.4-1.6-1.3-.8-1.6.5-1.5-2.6 1.2-1.1V7.6L1.7 6.5l1.5-2.6 1.6.5 1.3-.8Z" />
      <circle cx="8" cy="8.3" r="2" />
    </Icon>
  )
}

export function SearchIcon() {
  return <Icon><circle cx="7" cy="7" r="4" /><path d="m10 10 3 3" /></Icon>
}

export function BoardIcon() {
  return <Icon><rect x="2" y="3" width="12" height="10" rx="1" /><path d="M6 3v10M10 3v10" /></Icon>
}

export function TableIcon() {
  return <Icon><rect x="2" y="3" width="12" height="10" rx="1" /><path d="M2 6.5h12M2 10h12M6 6.5V13" /></Icon>
}

export function SortIcon({ direction }: { direction?: 'ascending' | 'descending' }) {
  const path = direction === 'ascending' ? 'm4.5 9.5 3.5-3.5 3.5 3.5'
    : direction === 'descending' ? 'm4.5 6.5 3.5 3.5 3.5-3.5'
    : 'm5 8 3-3 3 3-3 3Z'
  return <Icon><path d={path} /></Icon>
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

export function PersonIcon({ agent }: { agent: boolean }) {
  return agent
    ? <Icon><rect x="2.5" y="5" width="11" height="8" rx="2" /><path d="M8 5V2.5M5.5 9h.01m5 0h.01" /></Icon>
    : <Icon><circle cx="8" cy="5" r="2.5" /><path d="M3 13v-1a3 3 0 0 1 3-3h4a3 3 0 0 1 3 3v1" /></Icon>
}
