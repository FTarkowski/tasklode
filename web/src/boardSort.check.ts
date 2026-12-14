import assert from 'node:assert/strict'
import type { Card } from './api.ts'
import { parseBoardSort, sortBoardCards } from './boardSort.ts'
import type { BoardSort } from './boardSort.ts'

function card(id: string, fields: Partial<Card> = {}): Card {
  return {
    id, path: `${id}.md`, title: id, status: 'todo', assignees: [], tags: [],
    due: null, priority: null, rank: null, updated: null, version: 'a', ...fields,
  }
}

const a = card('TL-10', { title: 'Gamma', priority: 'low', due: '2026-12-10', created: '2026-12-09' })
const b = card('TL-8', { title: 'alpha', priority: 'critical', created: '2026-12-01', updated: '2026-12-10T12:00:00+02:00' })
const c = card('TL-2', { title: 'Alpha', priority: 'critical', due: '2026-12-01', created: '2026-12-01', updated: '2026-12-10T10:00:00Z' })
const d = card('legacy', { priority: 'unknown', due: 'invalid', updated: '2026-12-10T11:00:00Z' })
const e = card('TL-1', { title: '', priority: 'medium' })
const cards = [a, b, d, c, e]
const priorities = ['critical', 'high', 'medium', 'low']

const cases: [BoardSort, Card[]][] = [
  ['manual', cards],
  ['priority', [b, c, e, a, d]],
  ['-priority', [a, e, b, c, d]],
  ['due', [c, a, b, d, e]],
  ['-due', [a, c, b, d, e]],
  ['created', [b, c, a, d, e]],
  ['-created', [a, b, c, d, e]],
  ['updated', [b, c, d, a, e]],
  ['-updated', [d, b, c, a, e]],
  ['id', [e, c, b, a, d]],
  ['-id', [a, b, c, e, d]],
  ['title', [b, c, a, d, e]],
  ['-title', [d, a, b, c, e]],
]
for (const [sort, expected] of cases) assert.deepEqual(sortBoardCards(cards, priorities, sort), expected, sort)
assert.deepEqual(cards, [a, b, d, c, e])
assert.deepEqual(sortBoardCards(cards, ['low', 'medium', 'critical'], 'priority'), [a, e, b, c, d])
assert.equal(parseBoardSort('manual'), 'manual')
assert.equal(parseBoardSort('-created'), '-created')
assert.equal(parseBoardSort('-manual'), null)
assert.equal(parseBoardSort('status'), null)

console.log('Board sort checks passed (manual order, all fields and directions, missing values, stable ties, and custom priority order).')
