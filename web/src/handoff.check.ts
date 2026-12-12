import assert from 'node:assert/strict'
import { handoffRange } from './handoff.ts'

const body = '🐙\r\n<!--\r\n## Handoff\r\n-->\r\n````md\r\n```\r\n## Handoff\r\n````\r\n' +
  '    ## Handoff\r\n  ## Handoff\r\n\r\n- Done: Try it\r\n### Context\r\nRead this.\r\n\r\n# Notes'
const range = handoffRange(body)
assert.ok(range)
assert.equal(body.slice(range.start, range.content_start), '  ## Handoff\r\n')
assert.equal(body.slice(range.content_start, range.end), '\r\n- Done: Try it\r\n### Context\r\nRead this.\r\n\r\n')
assert.equal(body.slice(range.end), '# Notes')
assert.equal(handoffRange('### Handoff\n\n> ## Handoff\n'), undefined)
assert.deepEqual(handoffRange('## Handoff'), { start: 0, content_start: 10, end: 10 })
console.log('Handoff parser checks passed (6 assertions).')
