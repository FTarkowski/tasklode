import assert from 'node:assert/strict'
import { clampBoardColumnWidth, clampColumnWidth, readBoardColumnWidths } from './columnWidths.ts'

assert.equal(clampColumnWidth(10), 56)
assert.equal(clampBoardColumnWidth(100), 200)
assert.equal(clampBoardColumnWidth(800.1), 800)
assert.equal(clampBoardColumnWidth(401.5), 402)
assert.deepEqual(
  readBoardColumnWidths('{"main":{"todo":200,"done":800,"small":199,"fraction":250.5,"text":"320"},"other":{"todo":460}}'),
  { main: { todo: 200, done: 800 }, other: { todo: 460 } },
)
assert.deepEqual(readBoardColumnWidths('{'), {})
