import assert from 'node:assert/strict'
import type { BoardColumn, Card } from './api.ts'
import { formatUpdated, taskNumber } from './cardDisplay.ts'
import { clampColumnWidth, readColumnWidths } from './columnWidths.ts'
import { nextTableSort, parseTableSort, resolveTableSort, sortTableCards } from './tableSort.ts'
import type { TableSort } from './tableSort.ts'

function card(id: string, fields: Partial<Card>): Card {
  return { id, path: `${id}.md`, title: id, status: 'todo', assignees: [], tags: [], due: null, priority: null, rank: null, updated: null, version: 'a', ...fields }
}

const columns: BoardColumn[] = ['todo', 'review'].map((id) => ({
  id, name: id, color: null, description: null, limit: null,
}))
const board = { columns, priorities: ['urgent', 'high', 'low'] }
const a = card('TL-10', { title: 'Gamma', area: 'Website', rank: 'a', priority: 'low', tags: ['ui'], assignees: ['@amy'] })
const b = card('TL-2', { title: 'Alpha', area: 'Platform', rank: 'b', priority: 'urgent', tags: ['api'], assignees: ['@zoe'], due: '2026-12-10', updated: '2026-12-10T12:00:00+02:00' })
const c = card('TL-3', { title: 'Beta', rank: 'a', status: 'review', tags: ['docs'], due: '2026-12-01', updated: '2026-12-10T11:00:00Z' })
const d = card('TL-4', { title: 'Gamma', rank: 'b', status: 'review', priority: 'urgent', due: '2026-12-10', updated: '2026-12-10T10:00:00Z' })
const cards = [a, b, c, d]

const cases: [TableSort, Card[]][] = [
  [null, [a, b, c, d]],
  ['id', [b, c, d, a]],
  ['area', [b, a, c, d]],
  ['-area', [a, b, c, d]],
  ['title', [b, c, a, d]],
  ['status', [a, b, c, d]],
  ['-status', [c, d, a, b]],
  ['priority', [a, b, d, c]],
  ['-priority', [b, d, a, c]],
  ['assignees', [c, d, a, b]],
  ['-tags', [a, c, b, d]],
  ['due', [c, b, d, a]],
  ['-due', [b, d, c, a]],
  ['updated', [b, d, c, a]],
  ['-updated', [c, b, d, a]],
]

function expectOrder(actual: Card[], expected: Card[], label: string) {
  if (actual.length !== expected.length || actual.some((card, index) => card !== expected[index])) {
    throw new Error(`${label}: expected ${expected.map(({ id }) => id)}, got ${actual.map(({ id }) => id)}.`)
  }
}

for (const [sort, expected] of cases) expectOrder(sortTableCards(cards, board, sort), expected, sort ?? 'board order')
expectOrder(cards, [a, b, c, d], 'source order')
// Optimistic moves update array order before the card's new rank comes back from the API.
expectOrder(sortTableCards([b, c, d, a], board, null), [b, a, c, d], 'optimistic move')

const sortCases: [TableSort, TableSort][] = [
  [parseTableSort('priority'), 'priority'],
  [parseTableSort('-area'), '-area'],
  [parseTableSort('-due'), '-due'],
  [parseTableSort('updated'), 'updated'],
  [parseTableSort('-updated'), '-updated'],
  [parseTableSort('created'), null],
  [parseTableSort(null), null],
  [nextTableSort(null, 'due'), 'due'],
  [nextTableSort('due', 'due'), '-due'],
  [nextTableSort('-due', 'due'), null],
  [nextTableSort('-due', 'priority'), 'priority'],
]

for (const [actual, expected] of sortCases) {
  if (actual !== expected) throw new Error(`Expected sort ${expected}, got ${actual}.`)
}

const savedSorts: Record<string, TableSort> = { main: 'title', other: '-priority', reset: null }
const resolutionCases: [string | null, string, TableSort, TableSort][] = [
  ['-due', 'main', null, '-due'],
  ['created', 'main', null, 'title'],
  [null, 'main', null, 'title'],
  [null, 'other', null, '-priority'],
  [null, 'new', null, null],
  [null, 'new', 'status', 'status'],
  [null, 'reset', 'status', null],
  [null, 'constructor', null, null],
]
for (const [url, id, local, expected] of resolutionCases) {
  assert.equal(resolveTableSort(parseTableSort(url) ?? undefined, id, savedSorts, local).sort, expected)
}
assert.equal(resolveTableSort(null, 'main', savedSorts, null).sort, null)

const now = Date.parse('2026-12-11T12:00:00Z')
const dates = [
  ['2026-12-11T12:00:00+02:00', '2h ago'],
  ['2026-12-11T11:45:00Z', '15m ago'],
  ['2026-12-10', 'Dec 10'],
  ['unknown', 'unknown'],
]

for (const [value, expected] of dates) {
  const actual = formatUpdated(value, now)
  if (actual !== expected) throw new Error(`Expected updated date ${expected}, got ${actual}.`)
}

for (const [id, number] of [['TL-4', '#4'], ['PROJ-TEAM-42', '#42'], ['legacy', 'legacy']]) {
  if (taskNumber(id) !== number) throw new Error(`Expected ${number} for ${id}.`)
}

assert.deepEqual([20, 56, 125.1, 800, 900].map(clampColumnWidth), [56, 56, 126, 800, 800])
assert.deepEqual(readColumnWidths('{"title":240,"status":56,"tags":900,"due":60.5,"id":"88","other":80}'),
  { title: 240, status: 56 })
assert.deepEqual(readColumnWidths('[invalid'), {})
assert.deepEqual(readColumnWidths(null), {})

console.log(`Table sort, number, date, and width checks passed (${cases.length + sortCases.length + resolutionCases.length + dates.length + 10} cases).`)
