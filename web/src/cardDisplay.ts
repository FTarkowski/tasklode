import type { AnimationEvent, CSSProperties } from 'react'
import type { BoardColumn } from './api.ts'
import { t, locale } from './i18n/index.ts'

const updatedDateFormat = new Intl.DateTimeFormat(locale, {
  month: 'short',
  day: 'numeric',
  timeZone: 'UTC',
})

export function taskNumber(id: string): string {
  const number = id.match(/-(\d+)$/)?.[1]
  return number ? `#${number}` : id
}

export function syncPriorityPulse(event: AnimationEvent<HTMLSpanElement>) {
  if (event.animationName !== 'priority-pulse') return
  for (const animation of event.currentTarget.getAnimations({ subtree: true })) {
    if (animation instanceof CSSAnimation && animation.animationName === 'priority-pulse') {
      animation.startTime = 0
    }
  }
}

export function formatUpdated(value: string, now = Date.now()): string {
  const timestamp = Date.parse(value)
  if (!Number.isFinite(timestamp)) return value

  const minutes = Math.floor((now - timestamp) / 60_000)
  if (minutes < 0 || minutes >= 24 * 60 || /^\d{4}-\d{2}-\d{2}$/.test(value)) {
    return updatedDateFormat.format(timestamp)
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
