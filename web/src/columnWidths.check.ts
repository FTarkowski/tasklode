import assert from 'node:assert/strict'
import { clampBoardColumnWidth, clampColumnWidth, fitBoardColumnWidth, readBoardColumnWidths } from './columnWidths.ts'

assert.equal(fitBoardColumnWidth(1024, 3, 12, 200, 800), 333)
assert.equal(fitBoardColumnWidth(1014, 3, 12, 200, 800), 330)
assert.equal(fitBoardColumnWidth(1014, 2, 12, 200, 800), 501)
assert.equal(fitBoardColumnWidth(600, 3, 12, 200, 800), 200)
assert.equal(fitBoardColumnWidth(2000, 2, 12, 200, 800), 800)
assert.equal(fitBoardColumnWidth(320, 0, 12, 200, 800), 200)

assert.equal(clampColumnWidth(10), 56)
assert.equal(clampBoardColumnWidth(100), 200)
assert.equal(clampBoardColumnWidth(800.1), 800)
assert.equal(clampBoardColumnWidth(401.5), 402)
assert.deepEqual(
  readBoardColumnWidths('{"main":{"todo":200,"done":800,"small":199,"fraction":250.5,"text":"320"},"other":{"todo":460}}'),
  { main: { todo: 200, done: 800 }, other: { todo: 460 } },
)
assert.deepEqual(readBoardColumnWidths('{'), {})
