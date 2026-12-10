import type { CSSProperties } from 'react'
import type { BoardColumn } from './api.ts'

export function localDate(): string {
  const date = new Date()
  const month = String(date.getMonth() + 1).padStart(2, '0')
  const day = String(date.getDate()).padStart(2, '0')
  return `${date.getFullYear()}-${month}-${day}`
}

export function statusStyle(color: BoardColumn['color']): CSSProperties {
  return { '--status': color?.startsWith('#') ? color : `var(--color-${color ?? 'gray'})` } as CSSProperties
}
