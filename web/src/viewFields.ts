import { tableFields } from './tableSort.ts'
import type { TableField } from './tableSort.ts'

const cardHeadingFields = ['status', 'area', 'id', 'priority'] as const
const defaultCardFields = [...cardHeadingFields, 'assignees', 'tags', 'due'] as const
export const allCardFields = [...defaultCardFields, 'updated', 'updated_by'] as const
export type CardField = (typeof allCardFields)[number]
export type TaskIdDisplay = 'short' | 'full'

export function resolveCardFields(fields: CardField[] | undefined, hidden: string[]): CardField[] {
  return fields ?? defaultCardFields.filter((field) => field === 'status' || field === 'id' || !hidden.includes(field))
}

export function splitCardFields(fields: CardField[]) {
  // Keep the existing two metadata rows while allowing fields to move between them.
  const headingSize = cardHeadingFields.filter((field) => fields.includes(field)).length
  return { heading: fields.slice(0, headingSize), details: fields.slice(headingSize) }
}

export function resolveTableColumns(order: TableField[] = []): TableField[] {
  return [...order, ...tableFields.filter((field) => !order.includes(field))]
}

export function visibleTableColumns(order: TableField[], hidden: string[]): TableField[] {
  return order.filter((field) => field === 'title' || !hidden.includes(field))
}

export function pinnedTableColumns(fields: TableField[]): TableField[] {
  const firstUnpinned = fields.findIndex((field) => field !== 'id' && field !== 'title')
  return firstUnpinned === -1 ? fields : fields.slice(0, firstUnpinned)
}

export function moveField<Field>(fields: Field[], index: number, step: -1 | 1): Field[] {
  const next = index + step
  if (index < 0 || index >= fields.length || next < 0 || next >= fields.length) return fields
  const order = [...fields]
  order[index] = fields[next]
  order[next] = fields[index]
  return order
}

export function readFieldList<Field extends string>(text: string | null, allowed: readonly Field[]): Field[] | undefined {
  if (text === null) return undefined
  try {
    const value: unknown = JSON.parse(text)
    if (Array.isArray(value) && value.every((field) => allowed.includes(field)) && new Set(value).size === value.length) {
      return value
    }
  } catch {
    // Ignore malformed browser storage.
  }
}
