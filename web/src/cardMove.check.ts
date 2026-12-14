import type { Card } from './api.ts'
import { applyCardMove, dropSlot, resolveCardMove } from './cardMove.ts'

function card(id: string, status = 'todo'): Card {
  return { id, path: `${id}.md`, status, title: id, assignees: [], tags: [], due: null, priority: null, rank: null, updated: null, version: 'a' }
}

const first = card('TL-1')
const second = card('TL-3')
const full = [card('TL-2'), first, card('TL-4'), second, card('TL-5')]
const source = card('TL-6', 'review')
const cases = [
  { index: 0, visible: [first, second], before: 'TL-1', order: 'TL-2,TL-6,TL-1,TL-4,TL-3,TL-5' },
  { index: 1, visible: [first, second], before: 'TL-4', order: 'TL-2,TL-1,TL-6,TL-4,TL-3,TL-5' },
  { index: 2, visible: [first, second], before: 'TL-5', order: 'TL-2,TL-1,TL-4,TL-3,TL-6,TL-5' },
  { index: 0, visible: [], before: null, order: 'TL-2,TL-1,TL-4,TL-3,TL-5,TL-6' },
  { index: 5, visible: full, before: null, order: 'TL-2,TL-1,TL-4,TL-3,TL-5,TL-6' },
]

for (const { index, visible, before, order } of cases) {
  const move = resolveCardMove(source.id, { status: source.status, index: 0 }, { status: 'todo', index }, full, visible)
  if (!move || move.before !== before) throw new Error(`Expected before ${before}, got ${move?.before}.`)

  const cards = applyCardMove([...full, source], move)
  const actual = cards.filter((card) => card.status === 'todo').map(({ id }) => id).join()
  if (cards.length !== full.length + 1 || actual !== order) throw new Error(`Expected ${order}, got ${actual}.`)
}

const origin = { status: 'todo', index: 0 }
const unchanged = resolveCardMove(first.id, origin, origin, full, [first, second])
if (unchanged) throw new Error('An unchanged visible position must not send a move.')

const reordered = resolveCardMove(first.id, origin, { status: 'todo', index: 1 }, full, [first, second])
if (reordered?.before !== 'TL-5') throw new Error('Expected the hidden successor when reordering within a column.')

const empty = resolveCardMove(source.id, { status: source.status, index: 0 }, { status: 'done', index: 0 }, [], [])
if (empty?.before !== null) throw new Error('A move into an empty column must append.')

if (dropSlot({ status: 'todo', index: 1 }, origin) !== 2 || dropSlot({ status: 'review', index: 1 }, origin) !== 1) {
  throw new Error('Only destinations following the original slot leave room for the placeholder.')
}

const sorted = [second, first]
const sortedReorder = resolveCardMove(second.id, origin, { status: 'todo', index: 1 }, full, sorted, false)
if (sortedReorder) throw new Error('Dropping inside a sorted column must not change its manual order.')

const sortedTransfer = resolveCardMove(source.id, { status: source.status, index: 0 }, origin, full, sorted, false)
if (sortedTransfer?.status !== 'todo' || sortedTransfer.before !== null) {
  throw new Error('Dropping into a sorted column must append to its manual order.')
}

console.log(`Card move checks passed (${cases.length + 6} cases).`)
