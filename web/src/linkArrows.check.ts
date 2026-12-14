import assert from 'node:assert/strict'
import { layoutLinkArrows, linkColor, LINK_GAP, MIN_LINK_REACH, selectLinkArrows } from './linkArrows.ts'

const task = { id: 'TL-5', blocked_by: ['TL-4', 'TL-7', 'TL-4'], next_steps: ['TL-9', 'TL-5'] }
const visible = new Set(['TL-4', 'TL-5', 'TL-9', 'TL-10'])
const arrows = selectLinkArrows(task, visible)
assert.deepEqual(arrows, [
  { from: 'TL-4', to: 'TL-5', kind: 'waiting', number: 1 },
  { from: 'TL-5', to: 'TL-9', kind: 'next', number: 3 },
])
assert.deepEqual(selectLinkArrows(task, new Set(['TL-4'])), [])

const settings = {
  priority_colors: { high: '#12ab34' },
  priority_defaults: { high: { color: 'yellow', animate: true }, low: { color: 'gray', animate: false } },
} as const
const priorities = new Map([['TL-4', 'high'], ['TL-5', 'low'], ['TL-9', 'other']])
assert.deepEqual(arrows.map(({ from }) => linkColor(priorities.get(from) ?? null, settings)),
  ['#12ab34', 'var(--color-gray, var(--accent))'])
for (const priority of [null, 'missing', 'constructor']) assert.equal(linkColor(priority, settings), 'var(--accent)')

const left = { left: 10, right: 110, top: 20, bottom: 60 }
const right = { left: 142, right: 242, top: 220, bottom: 260 }
const lower = { ...left, top: 220, bottom: 260 }
const aligned = { ...right, top: left.top, bottom: left.bottom }

function curve(source: typeof left, target: typeof left) {
  const { from, to } = arrows[0]
  return layoutLinkArrows(arrows, new Map([[from, source], [to, target]]), { x: 10, y: 20 })[0]
}

const stacked = curve(left, right)
assert.deepEqual(stacked.start, { x: 100, y: 20 })
assert.deepEqual(stacked.end, { x: 132, y: 220 })
assert.ok(stacked.first.y > stacked.start.y && stacked.last.y < stacked.end.y)
assert.deepEqual(stacked.label, stacked.middle)
assert.equal(curve(right, left).end.x, 100)
assert.ok(curve(left, lower).middle.x > stacked.middle.x)
assert.ok(curve(left, lower).middle.x > curve(left, { ...lower, top: 100, bottom: 140 }).middle.x)

for (const [source, target] of [[left, right], [right, left], [left, lower], [left, aligned], [aligned, left]]) {
  const { start, first, last, end, headOutline } = curve(source, target)
  assert.ok(Math.hypot(first.x - start.x, first.y - start.y) >= MIN_LINK_REACH - 1e-9)
  assert.ok(Math.hypot(end.x - last.x, end.y - last.y) >= MIN_LINK_REACH - 1e-9)
  const targetLeftEdge = source.right <= target.left
  assert.ok(targetLeftEdge ? last.x < end.x : last.x > end.x)
  const [tip, ...wings] = headOutline.split(' ')
  assert.equal(tip, `${end.x},${end.y}`)
  assert.ok(wings.every((wing) => targetLeftEdge ? Number(wing.split(',')[0]) < end.x : Number(wing.split(',')[0]) > end.x))
}

const level = curve(left, aligned)
assert.ok(level.middle.y < level.start.y)
assert.ok(level.first.x <= level.end.x && level.last.x >= level.start.x)

const short = curve(left, { ...aligned, left: 154, right: 254 })
assert.match(short.path, /^M 100 20 C .* 144 20$/)
assert.equal(short.label.x, short.middle.x)
assert.ok(Math.abs(short.label.y - short.middle.y) >= 14)

const fan = [
  { from: 'TL-5', to: 'TL-9', kind: 'next', number: 1 },
  { from: 'TL-4', to: 'TL-5', kind: 'waiting', number: 2 },
  { from: 'TL-5', to: 'TL-10', kind: 'next', number: 3 },
] as const
const ports = layoutLinkArrows([...fan], new Map([
  ['TL-5', left], ['TL-9', right], ['TL-4', aligned], ['TL-10', { ...right, top: 120, bottom: 160 }],
]))
assert.equal(ports[0].start.y - ports[2].start.y, ports[2].start.y - ports[1].end.y)
assert.ok(ports[1].end.y < ports[2].start.y && ports[2].start.y < ports[0].start.y)

const parallel = [
  { from: 'TL-5', to: 'TL-9', kind: 'next', number: 1 },
  { from: 'TL-5', to: 'TL-10', kind: 'next', number: 2 },
] as const
// A compact fixture forces a bend offset in addition to the spaced ports.
const compact = { ...left, bottom: left.top + 10 }
const routes = layoutLinkArrows([...parallel], new Map([
  ['TL-5', compact], ['TL-9', right], ['TL-10', { ...right, top: 219, bottom: 259 }],
]))
assert.ok(routes[0].middle.y - routes[1].middle.y >= LINK_GAP - 1e-9)
assert.ok(routes[0].start.y > routes[1].start.y)

const loops = layoutLinkArrows([...parallel], new Map([
  ['TL-5', left], ['TL-9', lower], ['TL-10', { ...left, top: 420, bottom: 460 }],
]))
assert.ok(loops[1].start.y < loops[0].start.y && loops[1].middle.x > loops[0].middle.x)
console.log('linkArrows: selection, priority colors, tangents, reach, arrowheads, short labels, ordered ports and midpoint gap checked')
