import type { CSSProperties } from 'react'
import type { BoardColumn } from './api.ts'
import type { TaskIdDisplay } from './viewFields.ts'
import { t, locale } from './i18n/index.ts'

export type DateFormat = 'short' | 'dmy' | 'mdy'

export function parseDateFormat(value: unknown): DateFormat | undefined {
  if (value === 'numeric') return 'dmy'
  if (value === 'short' || value === 'dmy' || value === 'mdy') return value
}

const shortDateFormat = new Intl.DateTimeFormat(locale, {
  month: 'short',
  day: 'numeric',
  timeZone: 'UTC',
})

export function formatDate(value: string, format: DateFormat = 'short'): string {
  const timestamp = Date.parse(`${value}T00:00:00Z`)
  if (!Number.isFinite(timestamp)) return value
  if (format === 'short') return shortDateFormat.format(timestamp)

  const date = new Date(timestamp)
  const day = date.getUTCDate()
  const month = date.getUTCMonth() + 1
  if (format === 'mdy') return `${month}/${day}`
  return `${String(day).padStart(2, '0')}.${String(month).padStart(2, '0')}`
}

export function taskNumber(id: string): string {
  const number = id.match(/-(\d+)$/)?.[1]
  return number ? `#${number}` : id
}

export function displayTaskId(id: string, display?: TaskIdDisplay): string {
  return display === 'full' ? id : taskNumber(id)
}

export function formatUpdated(value: string, now = Date.now()): string {
  const timestamp = Date.parse(value)
  if (!Number.isFinite(timestamp)) return value

  const minutes = Math.floor((now - timestamp) / 60_000)
  if (minutes < 0 || minutes >= 24 * 60 || /^\d{4}-\d{2}-\d{2}$/.test(value)) {
    return shortDateFormat.format(timestamp)
  }
  if (minutes >= 60) {
    const count = Math.floor(minutes / 60)
    return t(count === 1 ? 'date.hoursAgo.one' : 'date.hoursAgo.other', { count })
  }
  return minutes === 0 ? t('date.now') : t(minutes === 1 ? 'date.minutesAgo.one' : 'date.minutesAgo.other', { count: minutes })
}

export function localDate(): string {
  const date = new Date()
  const month = String(date.getMonth() + 1).padStart(2, '0')
  const day = String(date.getDate()).padStart(2, '0')
  return `${date.getFullYear()}-${month}-${day}`
}

export function statusStyle(color: BoardColumn['color']): CSSProperties {
  return { '--status': color?.startsWith('#') ? color : `var(--color-${color ?? 'gray'})` } as CSSProperties
}
