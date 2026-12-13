import assert from 'node:assert/strict'
import { selectBoard } from './boardSelection.ts'

const boards = [{ id: 'main', path: 'tasks' }, { id: 'notes', path: 'notes' }]
assert.equal(selectBoard(boards, 'main', 'notes'), boards[0])
assert.equal(selectBoard(boards, null, 'notes'), boards[1])
assert.equal(selectBoard(boards, 'removed', 'notes'), boards[0])
assert.equal(selectBoard(boards, null, 'removed'), boards[0])
assert.equal(selectBoard(boards, null, null), boards[0])
assert.equal(selectBoard([], null, 'notes'), undefined)

console.log('6 board selection checks passed')
