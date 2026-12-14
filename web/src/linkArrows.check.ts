import assert from 'node:assert/strict'
import { linkCurve, selectLinkArrows } from './linkArrows.ts'

const task = { id: 'TL-5', blocked_by: ['TL-4', 'TL-7', 'TL-4'], next_steps: ['TL-9', 'TL-5'] }
const visible = new Set(['TL-4', 'TL-5', 'TL-9', 'TL-10'])
assert.deepEqual(selectLinkArrows(task, visible), [
  { from: 'TL-4', to: 'TL-5', kind: 'waiting', number: 1 },
  { from: 'TL-5', to: 'TL-9', kind: 'next', number: 3 },
])
assert.deepEqual(selectLinkArrows(task, new Set(['TL-4'])), [])

const left = { left: 10, right: 110, top: 20, bottom: 60 }
const right = { left: 210, right: 310, top: 60, bottom: 100 }
const lower = { ...left, top: 220, bottom: 260 }
assert.deepEqual(linkCurve(left, right, { x: 10, y: 20 }), {
  path: 'M 100 20 C 144 20, 156 60, 200 60',
  label: { x: 150, y: 40 },
})
assert.match(linkCurve(right, left).path, /^M 210 80 .* 110 40$/)
const aligned = { ...right, top: left.top, bottom: left.bottom }
assert.ok(linkCurve(left, aligned).label.y < 40)
assert.ok(linkCurve(aligned, left).label.y > 40)
const vertical = linkCurve(left, lower)
assert.match(vertical.path, /^M 110 40 .* 110 240$/)
assert.ok(vertical.label.x > linkCurve(left, { ...lower, top: 100, bottom: 140 }).label.x)
console.log('linkArrows: visible selection, numbering, direction and distance checked')
