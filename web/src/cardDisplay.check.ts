import assert from 'node:assert/strict'
import { formatDate } from './cardDisplay.ts'

assert.equal(formatDate('2026-12-16'), 'Dec 16')
assert.equal(formatDate('2026-12-16', 'numeric'), '12/16')
assert.equal(formatDate('2026-01-01', 'numeric'), '1/1')
assert.equal(formatDate('invalid', 'numeric'), 'invalid')
