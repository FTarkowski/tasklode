import type { Board, Card } from './api.ts'

type Rect = Pick<DOMRect, 'left' | 'right' | 'top' | 'bottom'>
type Point = { x: number; y: number }
type Arrow = ReturnType<typeof selectLinkArrows>[number]

export const MIN_LINK_REACH = 40
export const LINK_GAP = 8

export function selectLinkArrows(card: Pick<Card, 'id' | 'blocked_by' | 'next_steps'>, visible: ReadonlySet<string>) {
  if (!visible.has(card.id)) return []
  return [
    ...[...new Set(card.blocked_by)].map((id) => ({ from: id, to: card.id, kind: 'waiting' as const })),
    ...[...new Set(card.next_steps)].map((id) => ({ from: card.id, to: id, kind: 'next' as const })),
  ].map((edge, index) => ({ ...edge, number: index + 1 }))
    .filter(({ from, to }) => from !== to && visible.has(from) && visible.has(to))
}

export function linkColor(priority: Card['priority'], { priority_colors, priority_defaults }:
  Pick<Board, 'priority_colors' | 'priority_defaults'>) {
  const color = priority && (Object.hasOwn(priority_colors, priority) ? priority_colors[priority]
    : Object.hasOwn(priority_defaults, priority) ? priority_defaults[priority].color : undefined)
  return color ? color.startsWith('#') ? color : `var(--color-${color}, var(--accent))` : 'var(--accent)'
}

const centerY = (rect: Rect) => (rect.top + rect.bottom) / 2
const mix = (a: Point, b: Point, t: number) => ({ x: a.x + (b.x - a.x) * t, y: a.y + (b.y - a.y) * t })
const distance = (a: Point, b: Point) => Math.hypot(a.x - b.x, a.y - b.y)

function linkCurve(start: Point, end: Point, fromSide: number, toSide: number, bend: number) {
  const dx = Math.abs(end.x - start.x)
  const dy = end.y - start.y
  const across = fromSide !== toSide
  const reach = Math.max(MIN_LINK_REACH, Math.hypot(dx, dy) * 0.44)
  const loopReach = Math.max(MIN_LINK_REACH, Math.sqrt(20 * Math.abs(dy)))
  const rise = across ? dy * 0.38 : 0
  const horizontalReach = (vertical: number) => Math.max(
    Math.min(dx * 0.8, reach),
    Math.sqrt(Math.max(0, MIN_LINK_REACH ** 2 - vertical ** 2)),
  )
  const first = {
    x: start.x + fromSide * (across ? horizontalReach(rise + bend) : loopReach),
    y: start.y + rise + bend,
  }
  const last = {
    x: end.x + toSide * (across ? horizontalReach(bend - rise) : loopReach),
    y: end.y - rise + bend,
  }
  const middle = mix(mix(start, first, 0.75), mix(end, last, 0.75), 0.5)
  const tangentLength = distance(last, end)
  const tangent = { x: (end.x - last.x) / tangentLength, y: (end.y - last.y) / tangentLength }
  const base = { x: end.x - 13 * tangent.x, y: end.y - 13 * tangent.y }
  const wing = (side: number) => ({
    x: end.x + toSide * Math.max(1, toSide * (base.x - end.x - side * 5.5 * tangent.y)),
    y: base.y + side * 5.5 * tangent.x,
  })
  const head = [end, wing(1), wing(-1)]
  const headCenter = mix(end, mix(head[1], head[2], 0.5), 2 / 3)
  const points = (triangle: Point[]) => triangle.map(({ x, y }) => `${x},${y}`).join(' ')
  let label = middle
  if (distance(middle, base) < 14 || distance(middle, end) < 14 || distance(middle, start) < 11) {
    const before = mix(start, first, 0.5)
    const after = mix(last, end, 0.5)
    const length = distance(before, after)
    const along = length > 0 ? { x: (after.x - before.x) / length, y: (after.y - before.y) / length } : tangent
    // Keep an offset badge away from the head, whichever way the tangent points.
    const side = (base.x - middle.x) * -along.y + (base.y - middle.y) * along.x > 0 ? -1 : 1
    label = { x: middle.x - side * 15 * along.y, y: middle.y + side * 15 * along.x }
  }

  return {
    path: `M ${start.x} ${start.y} C ${first.x} ${first.y}, ${last.x} ${last.y}, ${end.x} ${end.y}`,
    start, first, last, end, middle, label,
    headOutline: points(head),
    headFill: points(head.map((point) => mix(point, headCenter, 0.15))),
  }
}

export function layoutLinkArrows<T extends Arrow>(arrows: T[], rects: ReadonlyMap<string, Rect>, origin: Point = { x: 0, y: 0 }) {
  const links = arrows.flatMap((arrow) => {
    const source = rects.get(arrow.from)
    const target = rects.get(arrow.to)
    if (!source || !target) return []
    const direction = source.right <= target.left ? 1 : target.right <= source.left ? -1 : 0
    const fromSide = direction || 1
    const toSide = -direction || 1
    const attach = (rect: Rect, side: number) => ({
      x: (side > 0 ? rect.right : rect.left) - origin.x,
      y: centerY(rect) - origin.y,
    })
    return [{ arrow, source, target, fromSide, toSide, start: attach(source, fromSide), end: attach(target, toSide), bend: 0 }]
  })
  const sides = new Map<string, { point: Point; rect: Rect; band: number; order: number; number: number }[]>()
  const corridors = new Map<string, typeof links>()
  for (const link of links) {
    const { arrow, start, end, source, target, fromSide, toSide } = link
    function attach(id: string, side: number, point: Point, rect: Rect, otherY: number) {
      const key = `${id}:${side}`
      const group = sides.get(key) ?? []
      // On one side of a column, the farther loop needs to enclose the nearer one.
      const band = fromSide === toSide ? Math.sign(otherY - centerY(rect)) : 0
      group.push({ point, rect, band, order: band ? -otherY : otherY, number: arrow.number })
      sides.set(key, group)
    }
    attach(arrow.from, fromSide, start, source, centerY(target))
    attach(arrow.to, toSide, end, target, centerY(source))
    if (fromSide !== toSide) {
      const key = `${Math.min(start.x, end.x)}:${Math.max(start.x, end.x)}`
      const group = corridors.get(key) ?? []
      group.push(link)
      corridors.set(key, group)
    }
  }
  for (const group of sides.values()) {
    group.sort((a, b) => a.band - b.band || a.order - b.order || a.number - b.number)
    const { top, bottom } = group[0].rect
    const step = Math.min(16, (bottom - top) / (group.length + 1))
    group.forEach(({ point }, index) => { point.y += (index - (group.length - 1) / 2) * step })
  }
  // shortcut: space corridor midpoints and ports, add obstacle routing if unrelated paths need collision avoidance.
  for (const group of corridors.values()) {
    const midY = ({ start, end }: typeof links[number]) => (start.y + end.y) / 2
    group.sort((a, b) => midY(a) - midY(b) || a.arrow.number - b.arrow.number)
    let previous = -Infinity
    let extra = 0
    for (const link of group) {
      const { start, end } = link
      // In a narrow gap, bow near-level links so their minimum reach cannot make them double back.
      const dx = Math.abs(end.x - start.x)
      const bow = Math.sqrt(Math.max(0, MIN_LINK_REACH ** 2 - (0.8 * dx) ** 2))
        * Math.max(0, 1 - Math.abs(end.y - start.y) / 100)
      const middle = midY(link) - bow * 0.75
      const spaced = Math.max(middle, previous + LINK_GAP)
      const offset = (spaced - middle) * 4 / 3
      link.bend = offset - bow
      extra = Math.max(extra, offset)
      previous = spaced
    }
    for (const link of group) link.bend -= extra / 2
  }
  return links.map(({ arrow, start, end, fromSide, toSide, bend }) => ({
    ...arrow, ...linkCurve(start, end, fromSide, toSide, bend),
  }))
}
