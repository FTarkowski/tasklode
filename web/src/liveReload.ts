import type { Board, Card } from './api.ts'

const retryDelays = [2000, 5000, 10_000] as const

export function retryDelay(failures: number): number {
  return retryDelays[Math.min(failures, retryDelays.length - 1)]
}

export function deferReload(dragging: boolean, pendingWrites: number, writeStarted = false): boolean {
  return dragging || pendingWrites > 0 || writeStarted
}

export const activityDuration = 60_000
export type CardActivity = { at: number; author?: string }
export type LocalCardChange = (boardId: string, before: Card, after: Card) => boolean
type BoardContent = Pick<Board, 'id' | 'path' | 'cards'>

export function detectCardActivity(
  previous: BoardContent | undefined,
  next: BoardContent | undefined,
  activity: ReadonlyMap<string, CardActivity> | undefined,
  at: number,
  currentUser: string | null,
  localChanges: LocalCardChange[],
): ReadonlyMap<string, CardActivity> {
  const recent = new Map<string, CardActivity>()
  if (!previous || !next || previous.id !== next.id || previous.path !== next.path) return recent

  const previousCards = new Map(previous.cards.map((card) => [card.path, card]))
  for (const card of next.cards) {
    const before = previousCards.get(card.path)
    if (!before) continue
    if (before.version === card.version) {
      const last = activity?.get(card.path)
      if (last && at - last.at < activityDuration) recent.set(card.path, last)
      continue
    }

    // shortcut: the update stamp is the only evidence of attribution, use operation events if exact provenance is needed.
    const author = before.updated !== card.updated || before.updated_by !== card.updated_by
      ? card.updated_by || undefined : undefined
    if (author === currentUser || localChanges.some((matches) => matches(next.id, before, card))) continue
    recent.set(card.path, { at, author })
  }
  return recent
}
