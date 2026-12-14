import type { Board, Card } from './api.ts'
import { taskNumber } from './cardDisplay.ts'
import { t } from './i18n/index.ts'

export const tableFields = ['id', 'title', 'area', 'status', 'priority', 'assignees', 'tags', 'due', 'updated'] as const
export type TableField = (typeof tableFields)[number]
export type TableSort = TableField | `-${TableField}` | null

export const tableFieldLabels: Record<TableField, string> = {
  id: t('field.number'),
  area: t('field.area'),
  title: t('field.title'),
  status: t('field.status'),
  priority: t('field.priority'),
  assignees: t('field.assignees'),
  tags: t('field.tags'),
  due: t('field.due'),
  updated: t('field.updated'),
}

const collator = new Intl.Collator(undefined, { numeric: true, sensitivity: 'base' })

export function parseTableSort(value: string | null): TableSort {
  const field = tableFields.find((field) => value === field || value === `-${field}`)
  return field && value === `-${field}` ? `-${field}` : field ?? null
}

export function resolveTableSort(
  override: TableSort | undefined,
  boardId: string | undefined,
  byBoard: Record<string, TableSort> | undefined,
  local: TableSort,
) {
  const saved = boardId !== undefined && byBoard && Object.hasOwn(byBoard, boardId)
    ? byBoard[boardId] ?? null : local
  return { sort: override === undefined ? saved : override, saved }
}

export function nextTableSort(sort: TableSort, field: TableField): TableSort {
  if (sort === field) return `-${field}`
  return sort === `-${field}` ? null : field
}

export function sortTableCards(cards: Card[], board: Pick<Board, 'columns' | 'priorities'>, sort: TableSort): Card[] {
  const columns = new Map(board.columns.map(({ id }, index) => [id, index]))
  const priorities = new Map(board.priorities.map((id, index) => [id, board.priorities.length - index]))
  const descending = sort?.startsWith('-') ?? false
  const field = descending ? sort?.slice(1) : sort
  const direction = descending ? -1 : 1

  function columnOrder(a: Card, b: Card): number {
    return (columns.get(a.status) ?? columns.size) - (columns.get(b.status) ?? columns.size)
  }

  function compare(a: Card, b: Card): number {
    switch (field) {
      case 'area':
        if (!a.area || !b.area) return Number(!a.area) - Number(!b.area)
        return direction * collator.compare(a.area, b.area)
      case 'status':
        return direction * columnOrder(a, b)
      case 'priority': {
        const left = priorities.get(a.priority ?? '')
        const right = priorities.get(b.priority ?? '')
        if (left === undefined || right === undefined) return Number(left === undefined) - Number(right === undefined)
        return direction * (left - right)
      }
      case 'due':
        if (!a.due || !b.due) return Number(!a.due) - Number(!b.due)
        return direction * (a.due > b.due ? 1 : a.due < b.due ? -1 : 0)
      case 'updated': {
        const left = Date.parse(a.updated ?? '')
        const right = Date.parse(b.updated ?? '')
        const leftMissing = Number.isNaN(left)
        const rightMissing = Number.isNaN(right)
        if (leftMissing || rightMissing) return Number(leftMissing) - Number(rightMissing)
        return direction * (left - right)
      }
      case 'assignees':
      case 'tags':
        return direction * collator.compare(a[field].join(', '), b[field].join(', '))
      case 'id':
        return direction * collator.compare(taskNumber(a.id), taskNumber(b.id))
      case 'title':
        return direction * collator.compare(a[field], b[field])
      default:
        return 0
    }
  }

  // The API and optimistic moves already put cards in order within each column.
  return cards.toSorted((a, b) => compare(a, b) || columnOrder(a, b))
}
