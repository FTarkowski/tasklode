import assert from 'node:assert/strict'
import { formatDate, parseDateFormat } from './cardDisplay.ts'

assert.equal(formatDate('2026-12-16'), 'Dec 16')
assert.equal(formatDate('2026-12-16', 'dmy'), '16.12')
assert.equal(formatDate('2026-02-03', 'dmy'), '03.02')
assert.equal(formatDate('2026-12-16', 'mdy'), '12/16')
assert.equal(formatDate('2026-02-03', 'mdy'), '2/3')
assert.equal(formatDate('invalid', 'mdy'), 'invalid')
assert.equal(parseDateFormat('numeric'), 'dmy')
assert.equal(parseDateFormat('invalid'), undefined)
