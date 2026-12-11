import assert from 'node:assert/strict'
import { activityDuration, deferReload, detectCardActivity, retryDelay } from './liveReload.ts'
import type { Card } from './api.ts'

function equal(actual: number | boolean, expected: number | boolean) {
  if (actual !== expected) throw new Error(`Expected ${expected}, got ${actual}.`)
}

for (const [failures, delay] of [[0, 2000], [1, 5000], [2, 10_000], [3, 10_000]]) {
  equal(retryDelay(failures), delay)
}
equal(deferReload(false, 0), false)
equal(deferReload(true, 0), true)
equal(deferReload(false, 1), true)
equal(deferReload(false, 0, true), true)

const card: Card = {
  id: 'TL-1', path: 'example/TL-1.md', version: 'a', title: 'Review the draft', status: 'todo',
  assignees: [], tags: [], due: null, priority: null, rank: null, updated: '2026-12-10T09:00:00Z', updated_by: '@sam',
}
const baseline = { id: 'main', path: 'example', cards: [card] }
const added = { ...card, id: 'TL-2', path: 'example/TL-2.md' }
const disk = { ...card, version: 'b' }
const attributed = { ...disk, version: 'c', updated: '2026-12-10T09:01:00Z', updated_by: '@mira' }
const self = { ...attributed, updated_by: '@sam' }
const reload = (after: Card, before = baseline, at = 100, currentUser: string | null = '@sam') =>
  detectCardActivity(before, { ...baseline, cards: [after, added] }, undefined, at, currentUser, [])

assert.equal(detectCardActivity(undefined, baseline, undefined, 0, '@sam', []).size, 0)
assert.equal(reload(card).size, 0)
assert.equal(reload(disk, { ...baseline, path: 'old-folder' }).size, 0)
assert.equal(reload(disk, { ...baseline, id: 'other' }).size, 0)
assert.deepEqual([...reload(disk)], [[card.path, { at: 100, author: undefined }]])
assert.deepEqual(reload(attributed).get(card.path), { at: 100, author: '@mira' })
assert.deepEqual(reload({ ...attributed, updated_by: undefined }).get(card.path), { at: 100, author: undefined })
assert.equal(reload(self).size, 0)
assert.equal(reload(self, baseline, 100, null).get(card.path)?.author, '@sam')
assert.equal(reload({ ...disk, path: 'example/renamed.md' }).size, 0)

const afterDisk = { ...baseline, cards: [disk] }
const first = reload(disk)
assert.deepEqual(detectCardActivity(afterDisk, afterDisk, first, 101, '@sam', []), first)
assert.equal(detectCardActivity(afterDisk, afterDisk, first, 100 + activityDuration, '@sam', []).size, 0)
assert.equal(detectCardActivity(afterDisk, { ...baseline, cards: [] }, first, 101, '@sam', []).size, 0)
assert.deepEqual(detectCardActivity(afterDisk, { ...baseline, cards: [attributed] }, first, 102, '@sam', []).get(card.path),
  { at: 102, author: '@mira' })
const local = (_: string, before: Card, after: Card) => before.path === card.path && after.version === disk.version
assert.equal(detectCardActivity(baseline, afterDisk, undefined, 100, null, [local]).size, 0)
assert.equal(detectCardActivity(baseline, { ...baseline, cards: [{ ...disk, version: 'c' }] }, undefined, 101, null, [local]).size, 1)
assert.equal(detectCardActivity(afterDisk, { ...baseline, cards: [self] }, first, 101, '@sam', []).size, 0)

console.log('Live reload checks passed (25 assertions).')
