import type { Card } from './api.ts'

type Rect = Pick<DOMRect, 'left' | 'right' | 'top' | 'bottom'>
type Point = { x: number; y: number }

export function selectLinkArrows(card: Pick<Card, 'id' | 'blocked_by' | 'next_steps'>, visible: ReadonlySet<string>) {
  if (!visible.has(card.id)) return []
  return [
    ...[...new Set(card.blocked_by)].map((id) => ({ from: id, to: card.id, kind: 'waiting' as const })),
    ...[...new Set(card.next_steps)].map((id) => ({ from: card.id, to: id, kind: 'next' as const })),
  ].map((edge, index) => ({ ...edge, number: index + 1 }))
    .filter(({ from, to }) => from !== to && visible.has(from) && visible.has(to))
}

export function linkCurve(source: Rect, target: Rect, origin: Point = { x: 0, y: 0 }) {
  const x = (rect: Rect) => (rect.left + rect.right) / 2 - origin.x
  const y = (rect: Rect) => (rect.top + rect.bottom) / 2 - origin.y
  const dx = x(target) - x(source)
  const dy = y(target) - y(source)
  const separateColumns = source.right <= target.left || target.right <= source.left
  const direction = separateColumns && dx > 0 ? 1 : -1
  const horizontal = (rect: Rect, side: number) => (side > 0 ? rect.right : rect.left) - origin.x
  const start = { x: horizontal(source, separateColumns ? direction : 1), y: y(source) }
  const end = { x: horizontal(target, separateColumns ? -direction : 1), y: y(target) }
  const reach = separateColumns
    ? Math.max(12, Math.abs(end.x - start.x) * 0.44)
    : Math.min(96, 20 + Math.abs(dy) * 0.22)
  const bend = separateColumns
    ? direction * Math.min(42, Math.abs(dx) * 0.1) * Math.max(0, 1 - Math.abs(dy) / 24)
    : 0
  const first = { x: start.x + (separateColumns ? direction : 1) * reach, y: start.y - bend }
  const last = { x: end.x - (separateColumns ? direction : -1) * reach, y: end.y - bend }
  const position = (a: number, b: number, c: number, d: number) => (a + 3 * b + 3 * c + d) / 8

  return {
    path: `M ${start.x} ${start.y} C ${first.x} ${first.y}, ${last.x} ${last.y}, ${end.x} ${end.y}`,
    label: {
      x: position(start.x, first.x, last.x, end.x),
      y: position(start.y, first.y, last.y, end.y),
    },
  }
}
