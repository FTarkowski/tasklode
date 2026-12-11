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

export function clampColumnWidth(width: number) {
  return Math.min(maxColumnWidth, Math.max(minColumnWidth, Math.ceil(width)))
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
