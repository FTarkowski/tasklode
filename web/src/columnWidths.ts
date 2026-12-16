import { tableFields } from './tableSort.ts'
import type { TableField } from './tableSort.ts'

export type ColumnWidths = Partial<Record<TableField, number>>

export const minColumnWidth = 56
export const maxColumnWidth = 800
export const defaultColumnWidths: Record<TableField, number> = {
  id: 88,
  title: 216,
  area: 144,
  status: 144,
  priority: 112,
  assignees: 160,
  tags: 160,
  due: 136,
  updated: 128,
}

export const minBoardColumnWidth = 200
export const defaultBoardColumnWidth = 320

function clampWidth(width: number, minimum: number) {
  return Math.min(maxColumnWidth, Math.max(minimum, Math.ceil(width)))
}

export function clampColumnWidth(width: number) {
  return clampWidth(width, minColumnWidth)
}

export function clampBoardColumnWidth(width: number) {
  return clampWidth(width, minBoardColumnWidth)
}

export function readBoardColumnWidths(text: string | null): Record<string, Record<string, number>> {
  function entries(value: unknown): [string, unknown][] {
    return value !== null && typeof value === 'object' && !Array.isArray(value) ? Object.entries(value) : []
  }
  try {
    return Object.fromEntries(entries(JSON.parse(text ?? '{}')).map(([board, columns]) =>
      [board, Object.fromEntries(entries(columns).flatMap(([column, width]) =>
        typeof width === 'number' && width === clampBoardColumnWidth(width) ? [[column, width]] : [],
      ))],
    ))
  } catch {
    return {}
  }
}

export function readColumnWidths(text: string | null): ColumnWidths {
  try {
    const data: unknown = JSON.parse(text ?? '{}')
    if (!data || typeof data !== 'object') return {}
    const widths: ColumnWidths = {}
    for (const field of tableFields) {
      const width: unknown = (data as Record<string, unknown>)[field]
      if (typeof width === 'number' && width === clampColumnWidth(width)) widths[field] = width
    }
    return widths
  } catch {
    return {}
  }
}
