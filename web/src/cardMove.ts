import type { Card, CardMove } from './api.ts'

export interface CardPosition {
  status: string
  index: number
}

export function dropSlot(destination: CardPosition, origin: CardPosition): number {
  return destination.index + Number(destination.status === origin.status && destination.index > origin.index)
}

export function resolveCardMove(
  id: string,
  origin: CardPosition,
  destination: CardPosition,
  column: readonly Card[],
  visibleColumn: readonly Card[],
  manual = true,
): CardMove | undefined {
  const { status, index } = destination
  if (status === origin.status && (!manual || index === origin.index)) return
  if (!manual) return { id, status, before: null }

  const full = column.filter((card) => card.id !== id)
  const visible = visibleColumn.filter((card) => card.id !== id)
  const previous = visible[index - 1]
  // Keep hidden cards in order and place the move directly after its visible predecessor.
  const before = previous ? full[full.findIndex((card) => card.id === previous.id) + 1] : visible[0]
  return { id, status, before: before?.id ?? null }
}

export function applyCardMove(cards: Card[], { id, status, before }: CardMove): Card[] {
  const source = cards.find((card) => card.id === id)
  if (!source) return cards

  const remaining = cards.filter((card) => card.id !== id)
  const beforeIndex = remaining.findIndex((card) => card.status === status && card.id === before)
  const index = beforeIndex === -1 ? remaining.length : beforeIndex
  return remaining.toSpliced(index, 0, { ...source, status })
}
