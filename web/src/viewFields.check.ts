import assert from 'node:assert/strict'
import { displayTaskId } from './cardDisplay.ts'
import { tableFields } from './tableSort.ts'
import {
  allCardFields, moveField, pinnedTableColumns, readFieldList, resolveCardFields, resolveTableColumns,
  splitCardFields, visibleTableColumns,
} from './viewFields.ts'

const cards = resolveCardFields(undefined, [])
assert.deepEqual(splitCardFields(cards), {
  heading: ['status', 'area', 'id', 'priority'],
  details: ['assignees', 'tags', 'due'],
})
assert.deepEqual(resolveCardFields(undefined, ['area', 'priority', 'id', 'status']), ['status', 'id', 'assignees', 'tags', 'due'])
assert.deepEqual(resolveCardFields([], ['id']), [])
const moved = moveField(cards, 4, -1)
assert.deepEqual(splitCardFields(moved), {
  heading: ['status', 'area', 'id', 'assignees'],
  details: ['priority', 'tags', 'due'],
})
assert.deepEqual(moveField(moved, 3, 1), cards)
assert.equal(moveField(cards, 0, -1), cards)
assert.equal(moveField(cards, cards.length - 1, 1), cards)

const defaults = resolveTableColumns()
assert.deepEqual(defaults, ['id', 'title', 'area', 'status', 'priority', 'assignees', 'tags', 'due', 'updated'])
assert.deepEqual(pinnedTableColumns(defaults), ['id', 'title'])
const reordered = visibleTableColumns(resolveTableColumns(['due', 'title', 'id']), ['id', 'title', 'tags'])
assert.deepEqual(reordered, ['due', 'title', 'area', 'status', 'priority', 'assignees', 'updated'])
assert.deepEqual(pinnedTableColumns(reordered), [])
assert.deepEqual(pinnedTableColumns(visibleTableColumns(defaults, ['id'])), ['title'])
assert.deepEqual(pinnedTableColumns(resolveTableColumns(['title', 'id'])), ['title', 'id'])

assert.deepEqual(readFieldList('[]', allCardFields), [])
assert.deepEqual(readFieldList('["updated_by","id"]', allCardFields), ['updated_by', 'id'])
for (const value of [null, 'false', '[', '["title"]', '["id","id"]', '[2]']) {
  assert.equal(readFieldList(value, allCardFields), undefined)
}
assert.deepEqual(readFieldList('["due","title"]', tableFields), ['due', 'title'])
assert.equal(displayTaskId('TL-42'), '#42')
assert.equal(displayTaskId('OPS-0042', 'short'), '#0042')
assert.equal(displayTaskId('OPS-0042', 'full'), 'OPS-0042')
assert.equal(displayTaskId('custom', 'short'), 'custom')
console.log('View field checks passed')
