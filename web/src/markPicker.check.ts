import assert from 'node:assert/strict'
import { nextMarkIndex } from './markPicker.ts'

const labels = ['Todo', 'In progress', 'In review', 'Done']
assert.equal(nextMarkIndex(labels, 3, 'ArrowDown'), 0)
assert.equal(nextMarkIndex(labels, 0, 'ArrowUp'), 3)
assert.equal(nextMarkIndex(labels, 2, 'Home'), 0)
assert.equal(nextMarkIndex(labels, 0, 'End'), 3)
assert.equal(nextMarkIndex(labels, 1, 'I'), 2)
assert.equal(nextMarkIndex(labels, 2, 'i'), 1)
assert.equal(nextMarkIndex(labels, 2, 'x'), -1)
assert.equal(nextMarkIndex(labels, 2, 'Enter'), -1)
assert.equal(nextMarkIndex([], 0, 'ArrowDown'), -1)
console.log('markPicker: 9 checks passed')
