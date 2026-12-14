import type { Board, Card } from './api.ts'

type Rect = Pick<DOMRect, 'left' | 'right' | 'top' | 'bottom'>
type Point = { x: number; y: number; radius?: number }
type Arrow = ReturnType<typeof selectLinkArrows>[number]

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

type Column = Pick<Rect, 'left' | 'right'> & { cards: ReadonlyMap<string, Rect> }
type Port = Point & { rect: Rect; other: Rect; column: number; side: number; loop: boolean }
type Lane = {
  inY: number
  outY: number
  left: number[]
  right: number[]
  x: number
  radius: number
  target?: Port
  paired?: { lane: Lane; direction: number }
}

const LINK_GAP = 8
const HEAD_LENGTH = 13
const BADGE_RADIUS = 9
const centerY = (rect: Rect) => (rect.top + rect.bottom) / 2
const distance = (a: Point, b: Point) => Math.abs(a.x - b.x) + Math.abs(a.y - b.y)
const mix = (a: Point, b: Point, t: number) => ({ x: a.x + (b.x - a.x) * t, y: a.y + (b.y - a.y) * t })

function spreadPorts(ports: Port[]) {
  // Nested loops leave a shared card in reverse order so the outer loop can enclose the inner one.
  const band = (port: Port) => port.loop ? Math.sign(centerY(port.other) - centerY(port.rect)) : 0
  const order = (port: Port) => centerY(port.other) * (port.loop ? -1 : 1)
  ports.sort((a, b) => band(a) - band(b) || order(a) - order(b) || a.other.left - b.other.left)
  const { top, bottom } = ports[0].rect
  const step = Math.min(14, (bottom - top - Math.min(12, (bottom - top) / 2)) / Math.max(1, ports.length - 1))
  ports.forEach((port, index) => {
    port.y += (index - (ports.length - 1) / 2) * step
  })
}

function gapTrack(gaps: [number, number][], ideal: number, tracks: number[], ports: number[]) {
  for (const spacing of [LINK_GAP, 3]) {
    const occupied = [...tracks.map((y) => [y - spacing, y + spacing]),
      ...ports.map((y) => [y - 7, y + 7])].sort(([a], [b]) => a - b)
    let best = Infinity
    function offer(top: number, bottom: number) {
      if (top > bottom) return
      const y = Math.max(top, Math.min(ideal, bottom))
      if (Math.abs(y - ideal) < Math.abs(best - ideal)) best = y
    }
    for (const [top, bottom] of gaps) {
      let start = top
      for (const [blockedTop, blockedBottom] of occupied) {
        offer(start, Math.min(bottom, blockedTop))
        start = Math.max(start, blockedBottom)
        if (start > bottom) break
      }
      offer(start, bottom)
    }
    if (Number.isFinite(best)) return best
  }
  return undefined
}

function placeLanes(lanes: Lane[], left: number, right: number) {
  if (!lanes.length) return
  const hits = (ys: number[], { inY, outY }: Lane) => {
    const top = Math.min(inY, outY)
    const bottom = Math.max(inY, outY)
    return ys.filter((y) => y >= top && y <= bottom).length
  }
  const ordered: Lane[] = []
  for (const lane of lanes) {
    // When A is left of B, only B's left legs and A's right legs can cross the other lane.
    const crossings = (a: Lane, b: Lane) => hits(b.left, a) + hits(a.right, b)
    let cost = ordered.reduce((sum, other) => sum + crossings(lane, other), 0)
    const pair = lane.paired ? ordered.indexOf(lane.paired.lane) : -1
    const first = lane.paired && lane.paired.direction > 0 ? pair + 1 : 0
    const last = lane.paired && lane.paired.direction < 0 ? pair : ordered.length
    let best = first === 0 ? cost : Infinity
    let index = first
    ordered.forEach((other, i) => {
      cost += crossings(other, lane) - crossings(lane, other)
      if (i + 1 >= first && i + 1 <= last && cost <= best) {
        best = cost
        index = i + 1
      }
    })
    ordered.splice(index, 0, lane)
  }
  const headLeft = Math.max(left, ...lanes.flatMap(({ target }) =>
    target?.side === 1 ? [target.x + HEAD_LENGTH] : []))
  const headRight = Math.min(right, ...lanes.flatMap(({ target }) =>
    target?.side === -1 ? [target.x - HEAD_LENGTH] : []))
  if (headRight - headLeft >= Math.max(0, ordered.length - 1) * 3) {
    left = headLeft
    right = headRight
  }
  // shortcut: below 3px per lane, spread across the available width until the board can widen gutters.
  const step = Math.min(LINK_GAP, Math.max(0, right - left) / Math.max(1, ordered.length - 1))
  ordered.forEach((lane, index) => {
    lane.x = (left + right) / 2 + (index - (ordered.length - 1) / 2) * step
  })
}

function drawLink(points: Point[]) {
  const vertices: Point[] = []
  for (const point of points) {
    const last = vertices.at(-1)
    if (last && last.x === point.x && last.y === point.y) continue
    const before = vertices.at(-2)
    if (before && last && ((before.x === last.x && last.x === point.x) ||
      (before.y === last.y && last.y === point.y))) vertices.pop()
    vertices.push(point)
  }

  const end = vertices.at(-1)!
  const start = vertices[0]
  const last = vertices.at(-2)!
  const base = { x: end.x - Math.sign(end.x - last.x) * HEAD_LENGTH, y: end.y }
  const head = [end, { ...base, y: base.y - 5.5 }, { ...base, y: base.y + 5.5 }]
  const headCenter = mix(end, base, 2 / 3)
  const coords = ({ x, y }: Point) => `${x} ${y}`
  const polygon = (triangle: Point[]) => triangle.map(({ x, y }) => `${x},${y}`).join(' ')
  let path = `M ${coords(start)}`
  let previous = start
  const segments: { from: Point; to: Point }[] = []
  for (let i = 1; i < vertices.length; i++) {
    const corner = vertices[i]
    const before = vertices[i - 1]
    const after = vertices[i + 1]
    const incoming = distance(before, corner)
    const outgoing = after ? distance(corner, after) : 0
    const radius = after ? Math.min(corner.radius ?? 8, incoming / 2, outgoing / 2,
      i === vertices.length - 2 ? Math.max(0, outgoing - HEAD_LENGTH) : Infinity) : 0
    const entry = radius ? mix(corner, before, radius / incoming) : corner
    const exit = radius && after ? mix(corner, after, radius / outgoing) : corner
    if (distance(previous, entry)) {
      segments.push({ from: previous, to: entry })
      path += ` L ${coords(entry)}`
    }
    if (radius) {
      const clockwise = (corner.x - before.x) * (after.y - corner.y)
        - (corner.y - before.y) * (after.x - corner.x) > 0
      path += ` A ${radius} ${radius} 0 0 ${Number(clockwise)} ${coords(exit)}`
    }
    previous = exit
  }

  const length = ({ from, to }: typeof segments[number]) => distance(from, to)
  const runs = segments.map((segment) => {
    if (segment.to !== end || length(segment) >= 2 * (HEAD_LENGTH + BADGE_RADIUS + 1)) return segment
    return { from: segment.from, to: length(segment) > HEAD_LENGTH ? base : segment.from }
  })
  const safe = runs.filter((segment) => length(segment) >= 2 * (BADGE_RADIUS + 1))
  const longest = (safe.length ? safe : runs).reduce((best, segment) =>
    length(segment) > length(best) ? segment : best)
  const label = mix(longest.from, longest.to, 0.5)
  return { path, start, end, segments, label, headOutline: polygon(head),
    headFill: polygon(head.map((point) => mix(point, headCenter, 0.15))) }
}

export function layoutLinkArrows<T extends Arrow>(
  arrows: T[], columns: Column[], endpoints: ReadonlyMap<string, Rect>, viewport: Rect,
) {
  const columnById = new Map(columns.flatMap(({ cards }, index) => [...cards.keys()].map((id) => [id, index] as const)))
  const links = arrows.flatMap((arrow) => {
    const source = endpoints.get(arrow.from)
    const target = endpoints.get(arrow.to)
    const from = columnById.get(arrow.from)
    const to = columnById.get(arrow.to)
    if (!source || !target || from === undefined || to === undefined || arrow.from === arrow.to) return []
    const direction = Math.sign(to - from)
    const port = (id: string, rect: Rect, other: Rect, column: number, side: number): Port & { id: string } => ({
      id, rect, other, column, side, loop: !direction,
      x: side > 0 ? rect.right : rect.left, y: centerY(rect),
    })
    return [{ arrow, direction, start: port(arrow.from, source, target, from, direction || 1),
      end: port(arrow.to, target, source, to, -direction || 1) }]
  })
  const groups = new Map<string, Port[]>()
  for (const { start, end } of links) {
    for (const port of [start, end]) {
      const key = `${port.id}:${port.side}`
      const group = groups.get(key) ?? []
      group.push(port)
      groups.set(key, group)
    }
  }
  for (const group of groups.values()) spreadPorts(group)

  const gutters: Lane[][] = columns.map(() => [])
  const tracks: number[][] = columns.map(() => [])
  const turns: number[][] = columns.map(() => [])
  const gaps = columns.map(({ cards }) => {
    const ranges: [number, number][] = []
    let top = viewport.top + 2
    for (const card of [...cards.values()].sort((a, b) => a.top - b.top)) {
      if (card.top - 2 >= top) ranges.push([top, card.top - 2])
      top = Math.max(top, card.bottom + 2)
    }
    if (top <= viewport.bottom - 2) ranges.push([top, viewport.bottom - 2])
    return ranges
  })
  const portYs: number[][] = columns.map(() => [])
  for (const { start, end } of links) {
    for (const port of [start, end]) {
      portYs[port.column].push(port.y)
      portYs[port.column + port.side]?.push(port.y)
    }
  }

  const routes = links.map(({ arrow, start, end, direction }) => {
    const legs: Lane[] = []
    function addLane(gutter: number, inY: number, outY: number, side: number, exitSide: number, target?: Port) {
      const next: Lane = { x: 0, radius: 8, inY, outY, left: [], right: [], target }
      if (side) (side > 0 ? next.left : next.right).push(inY)
      if (exitSide) (exitSide > 0 ? next.right : next.left).push(outY)
      gutters[gutter].push(next)
      legs.push(next)
      return next
    }
    const short = Math.abs(end.column - start.column) === 1 && Math.abs(end.y - start.y) < 24 &&
      (Math.abs(end.x - start.x) < 2 * (HEAD_LENGTH + BADGE_RADIUS + 1) || end.y !== start.y)
    if (short) {
      // Give a short link a straight run for its number, with a second lane to return to the target.
      const gutter = Math.min(start.column, end.column)
      const upper = Math.min(start.y, end.y) - 36
      const lower = Math.max(start.y, end.y) + 36
      const available: [number, number][] = [[viewport.top, upper], [lower, viewport.bottom]]
      const used = [...turns[gutter], ...tracks[gutter], ...tracks[gutter + 1]]
      const y = gapTrack(available, upper, used, portYs[gutter])
        ?? gapTrack([[-Infinity, Math.min(upper, viewport.top)], [Math.max(lower, viewport.bottom), Infinity]],
          upper, used, portYs[gutter])!
      turns[gutter].push(y)
      const first = addLane(gutter, start.y, y, direction, 0)
      addLane(gutter, y, end.y, 0, direction, end).paired = { lane: first, direction }
    } else {
      let y = start.y
      for (let column = start.column; ; column += direction) {
        const next = column + direction
        const gutter = direction < 0 ? next : column
        if (next === end.column) {
          addLane(gutter, y, end.y, direction || 1, direction || -1, end)
          break
        }
        const ideal = start.y + (end.y - start.y) * (next - start.column) / (end.column - start.column)
        const outside = Math.max(viewport.bottom, ...[...columns[next].cards.values()].map(({ bottom }) => bottom)) + 2
        const used = [...tracks[next], ...tracks[next - 1], ...(tracks[next + 1] ?? []), ...turns[next - 1], ...turns[next]]
        const track = gapTrack(gaps[next], ideal, used, portYs[next])
          ?? gapTrack([[outside, Infinity]], outside, used, portYs[next])!
        tracks[next].push(track)
        addLane(gutter, y, track, direction, direction)
        y = track
      }
    }
    return { arrow, start, end, legs }
  })

  gutters.forEach((lanes, i) => {
    const left = columns[i].right + 1
    const right = (columns[i + 1]?.left ?? columns[i].right + 16) - 1
    placeLanes(lanes, left, right)

    const cardRight = Math.max(columns[i].left, ...[...columns[i].cards.values()].map(({ right }) => right))
    const cardLeft = Math.min(columns[i + 1]?.right ?? Infinity,
      ...[...(columns[i + 1]?.cards.values() ?? [])].map(({ left }) => left))
    for (const lane of lanes) lane.radius = Math.max(0, Math.min(8, lane.x - cardRight, cardLeft - lane.x))
  })

  return routes.map(({ arrow, start, end, legs }) => ({
    ...arrow,
    ...drawLink([start, ...legs.flatMap(({ x, inY, outY, radius }) => [
      { x, y: inY, radius }, { x, y: outY, radius },
    ]), end].map(({ x, y, radius }) => ({ x: x - viewport.left, y: y - viewport.top, radius }))),
  }))
}
