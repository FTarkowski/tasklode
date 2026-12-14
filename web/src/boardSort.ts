import type { Card } from './api.ts'
import { taskNumber } from './cardDisplay.ts'

export const boardSortFields = ['priority', 'due', 'created', 'updated', 'id', 'title'] as const
export type BoardSortField = (typeof boardSortFields)[number]
export type BoardSort = 'manual' | BoardSortField | `-${BoardSortField}`
export type ColumnSorts = Record<string, Record<string, BoardSort | null>>

const collator = new Intl.Collator(undefined, { numeric: true, sensitivity: 'base' })

export function parseBoardSort(value: unknown): BoardSort | null {
  if (value === 'manual') return value
  const field = boardSortFields.find((field) => value === field || value === `-${field}`)
  return field && value === `-${field}` ? `-${field}` : field ?? null
}

export function sortBoardCards(cards: Card[], priorities: readonly string[], sort: BoardSort): Card[] {
  if (sort === 'manual') return cards
  const descending = sort.startsWith('-')
  const field = descending ? sort.slice(1) : sort
  const priorityOrder = new Map(priorities.map((id, index) => [id, priorities.length - index]))

  function value(card: Card): string | number | undefined {
    switch (field) {
      case 'priority':
        return priorityOrder.get(card.priority ?? '')
      case 'due':
      case 'created':
      case 'updated': {
        const date = Date.parse(card[field] ?? '')
        return Number.isNaN(date) ? undefined : date
      }
      case 'id': {
        const number = taskNumber(card.id)
        return number === card.id ? undefined : number
      }
      case 'title':
        return card.title || undefined
    }
  }

  // The input is in manual order, including optimistic moves whose ranks are still stale.
  return cards.map((card) => ({ card, value: value(card) })).sort((a, b) => {
    if (a.value === undefined || b.value === undefined) {
      return Number(a.value === undefined) - Number(b.value === undefined)
    }
    const order = typeof a.value === 'number' && typeof b.value === 'number'
      ? a.value - b.value
      : collator.compare(String(a.value), String(b.value))
    return descending ? -order : order
  }).map(({ card }) => card)
}
