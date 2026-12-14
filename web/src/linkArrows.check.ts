import assert from 'node:assert/strict'
import { layoutLinkArrows, linkColor, selectLinkArrows } from './linkArrows.ts'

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

const viewport = { left: 10, right: 500, top: 20, bottom: 420 }
const card = (left: number, top: number, bottom = top + 50) => ({ left, right: left + 100, top, bottom })
const column = (left: number, entries: [string, ReturnType<typeof card>][]) =>
  ({ left, right: left + 120, cards: new Map(entries) })
const edge = (from: string, to: string, number: number) => ({ from, to, kind: 'next' as const, number })
type Column = ReturnType<typeof column>
type Rect = ReturnType<typeof card>
type Point = { x: number; y: number }
const length = ({ from, to }: { from: Point; to: Point }) => Math.abs(from.x - to.x) + Math.abs(from.y - to.y)

function route(links: ReturnType<typeof edge>[], columns: Column[]) {
  const rects = new Map(columns.flatMap(({ cards }) => [...cards]))
  const shapes = layoutLinkArrows(links, columns, rects, viewport)
  assert.deepEqual(layoutLinkArrows(links, columns, rects, viewport), shapes)
  for (const shape of shapes) {
    const { path, start, end, label, headOutline, segments } = shape
    const target = rects.get(shape.to)!
    const source = rects.get(shape.from)!
    const sourceSide = start.x === source.left - viewport.left ? -1 : 1
    const targetSide = end.x === target.left - viewport.left ? -1 : 1
    assert.equal(start.x + viewport.left, sourceSide === 1 ? source.right : source.left)
    assert.equal(end.x + viewport.left, targetSide === 1 ? target.right : target.left)

    const last = segments.at(-1)!
    assert.equal(segments[0].to.y, start.y)
    assert.equal(Math.sign(segments[0].to.x - start.x), sourceSide)
    assert.equal(last.from.y, end.y)
    assert.equal(Math.sign(last.from.x - end.x), targetSide)
    const [tip, ...wings] = headOutline.split(' ')
    assert.equal(tip, `${end.x},${end.y}`)
    assert.ok(wings.every((wing) => Number(wing.split(',')[0]) === end.x + targetSide * 13))

    const contains = (rect: Rect, low: Point, high: Point) =>
      high.x + viewport.left > rect.left && low.x + viewport.left < rect.right &&
      high.y + viewport.top > rect.top && low.y + viewport.top < rect.bottom
    let previous = start
    const commands = path.match(/[MLA] [^MLA]+/g)!
    assert.equal(commands.join('').replaceAll(' ', ''), path.replaceAll(' ', ''))
    for (const command of commands.slice(1)) {
      const [letter, ...values] = command.trim().split(' ')
      const numbers = values.map(Number)
      assert.ok(numbers.every(Number.isFinite))
      const [x, y] = numbers.slice(-2)
      if (letter === 'A') {
        assert.equal(numbers.length, 7)
        assert.equal(numbers[0], numbers[1])
        assert.ok(numbers[0] > 0 && numbers[0] <= 8)
        assert.ok(Math.abs(Math.abs(x - previous.x) - numbers[0]) < 1e-8)
        assert.ok(Math.abs(Math.abs(y - previous.y) - numbers[0]) < 1e-8)
      } else {
        assert.equal(numbers.length, 2)
        assert.ok(x === previous.x || y === previous.y)
      }
      const low = { x: Math.min(x, previous.x), y: Math.min(y, previous.y) }
      const high = { x: Math.max(x, previous.x), y: Math.max(y, previous.y) }
      for (const [id, rect] of rects) assert.ok(!contains(rect, low, high), `Path crosses ${id}: ${path}`)
      previous = { x, y }
    }
    assert.equal(previous.x, end.x)
    assert.equal(previous.y, end.y)
    const runs = segments.filter((segment) => segment !== last || length(segment) >= 46)
    const longest = (runs.length ? runs : segments).reduce((a, b) => length(a) > length(b) ? a : b)
    // A link with only a short final run keeps its number between the start and the head.
    if (runs.length) assert.deepEqual(label, { x: (longest.from.x + longest.to.x) / 2, y: (longest.from.y + longest.to.y) / 2 })
    assert.ok(Math.hypot(label.x - (end.x + targetSide * 13), label.y - end.y) >= 9)
  }
  for (const [index, shape] of shapes.entries()) {
    for (const other of shapes.slice(index + 1)) {
      for (const a of shape.segments) for (const b of other.segments) {
        const axis = a.from.x === a.to.x ? 'x' : 'y'
        if (b.from[axis] !== b.to[axis] || a.from[axis] !== b.from[axis]) continue
        const along = axis === 'x' ? 'y' : 'x'
        assert.ok(Math.max(Math.min(a.from[along], a.to[along]), Math.min(b.from[along], b.to[along])) >=
          Math.min(Math.max(a.from[along], a.to[along]), Math.max(b.from[along], b.to[along])),
        `Links ${shape.number} and ${other.number} overlap`)
      }
    }
  }
  return shapes
}

const left = column(20, [['A', card(30, 95)], ['B', card(30, 200)], ['C', card(30, 280)]])
const middle = column(152, [['D', card(162, 95)], ['E', card(162, 153, 215)], ['F', card(162, 231, 295)]])
const right = column(284, [['G', card(294, 95)], ['H', card(294, 300)]])
const vertical = (shape: ReturnType<typeof route>[number]) =>
  shape.segments.filter(({ from, to }) => from.x === to.x).map(({ from }) => from.x + viewport.left)
const lanes = (shapes: ReturnType<typeof route>, min: number) => {
  const xs = shapes.flatMap(vertical).sort((a, b) => a - b)
  for (let i = 1; i < xs.length; i++) assert.ok(xs[i] - xs[i - 1] >= min - 1e-8, String(xs))
}

for (const [from, to] of [['A', 'D'], ['D', 'A']]) {
  // Neighbouring cards on one row: a straight run, no detour.
  const [short] = route([edge(from, to, 1)], [left, middle])
  assert.doesNotMatch(short.path, / A /)
  assert.equal(vertical(short).length, 0)
}

const fan = route([edge('A', 'F', 1), edge('D', 'A', 2), edge('A', 'E', 3)], [left, middle])
assert.equal(fan[0].start.y - fan[2].start.y, 14)
assert.equal(fan[2].start.y - fan[1].end.y, 14)
assert.equal(fan[2].start.y + viewport.top, 120)
lanes(fan, 3)

const loops = route([edge('A', 'B', 1), edge('A', 'C', 2)], [left, middle])
assert.equal(loops[0].start.y - loops[1].start.y, 14)
assert.ok(vertical(loops[1])[0] > vertical(loops[0])[0])
lanes(loops, 8)

const long = route([edge('A', 'H', 1), edge('G', 'A', 2), edge('E', 'A', 3)], [left, middle, right])
lanes(long, 3)
const tracks = long.slice(0, 2).map(({ segments }) => segments.find(({ from, to }) =>
  Math.min(from.x, to.x) + viewport.left < middle.cards.get('D')!.left &&
  Math.max(from.x, to.x) + viewport.left > middle.cards.get('D')!.right)!.from.y + viewport.top)
assert.ok(tracks[0] > 215 && tracks[0] < 231)
assert.ok(Math.abs(tracks[0] - tracks[1]) >= 8)

const [shortWithLong, through] = route([edge('A', 'D', 1), edge('A', 'H', 2)], [left, middle, right])
lanes([shortWithLong, through], 3)
assert.ok(shortWithLong.segments.at(-1)!.from.x <= shortWithLong.end.x - 13)
const headBase = shortWithLong.end.x - 13
assert.ok(!through.segments.some(({ from, to }) => from.x === to.x &&
  from.x > headBase && from.x < shortWithLong.end.x &&
  Math.min(from.y, to.y) < shortWithLong.end.y + 5.5 && Math.max(from.y, to.y) > shortWithLong.end.y - 5.5))

const full = column(152, [['I', card(162, 20, 420)]])
const [outside] = route([edge('A', 'G', 1)], [left, full, right])
assert.ok(outside.segments.some(({ from, to }) => from.y > 400 && length({ from, to }) > 100))
assert.deepEqual(layoutLinkArrows([edge('A', 'H', 1)], [left, right], left.cards, viewport), [])
console.log('linkArrows: selection, colors, orthogonal paths, card clearance, lane and track spacing, ports, arrowheads and labels checked')
