import type { CardOpen, TaskDetails, TaskFields, TaskPatch } from './api.ts'

export function opensCard(clickCount: number, pointerType: string, coarsePointer: boolean, sameCard: boolean, cardOpen: CardOpen = 'double_click'): boolean {
  if (clickCount === 0 || pointerType === 'touch' || (pointerType !== 'mouse' && coarsePointer)) return true
  return cardOpen === 'single_click' || (clickCount === 2 && sameCard)
}

export function withUrlParam(href: string, name: string, value: string | null): URL {
  const url = new URL(href)
  if (value) url.searchParams.set(name, value)
  else url.searchParams.delete(name)
  return url
}

export function cardUrl(href: string, board: string, card: string): URL {
  const url = withUrlParam(href, 'card', card)
  url.searchParams.set('board', board)
  return url
}

export function fieldPatch<K extends keyof TaskFields>(task: TaskDetails, key: K, value: TaskFields[K]): TaskPatch | undefined {
  const previous = task[key]
  const unchanged = Array.isArray(previous) && Array.isArray(value)
    ? previous.length === value.length && previous.every((item, index) => item === value[index])
    : previous === value
  if (!unchanged) return { version: task.version, fields: { [key]: value } }
}

export function bodyPatch(task: TaskDetails, body: string): TaskPatch | undefined {
  // A textarea exposes LF even when the file uses CRLF.
  if (body !== task.body.replace(/\r\n/g, '\n')) return { version: task.version, body }
}

export type TaskDraft = {
  base: TaskDetails
  body?: string
  title?: string
}

export function editDraft(task: TaskDetails, draft: TaskDraft | null, field: 'title' | 'body', value: string | null): TaskDraft | null {
  const base = draft?.base ?? task
  const original = field === 'body' ? base.body.replace(/\r\n/g, '\n') : base.title
  const next = { ...draft, base, [field]: value === null || value === original ? undefined : value }
  return next.body !== undefined || next.title !== undefined ? next : null
}
