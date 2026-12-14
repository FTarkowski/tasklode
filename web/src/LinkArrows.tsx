import { useId, useLayoutEffect, useState } from 'react'
import type { RefObject } from 'react'
import { linkCurve, selectLinkArrows } from './linkArrows.ts'

type Arrow = ReturnType<typeof selectLinkArrows>[number]

export default function LinkArrows({ board, arrows, fading }: {
  board: RefObject<HTMLDivElement | null>
  arrows: Arrow[]
  fading: boolean
}) {
  const marker = useId()
  const [shapes, setShapes] = useState<(Arrow & ReturnType<typeof linkCurve>)[]>([])
  useLayoutEffect(() => {
    const columns = board.current
    if (!columns || !arrows.length) return
    const ids = new Set(arrows.flatMap(({ from, to }) => [from, to]))
    const cards = new Map(
      Array.from(columns.querySelectorAll<HTMLElement>('[data-card-id]'))
        .filter((card) => ids.has(card.dataset.cardId!))
        .map((card) => [card.dataset.cardId!, card]),
    )
    let frame = 0

    const measure = () => {
      const viewport = columns.getBoundingClientRect()
      const origin = { x: viewport.left, y: viewport.top }
      const rects = new Map<string, DOMRect>()
      for (const [id, card] of cards) {
        const rect = card.getBoundingClientRect()
        const list = card.closest('.cards')?.getBoundingClientRect()
        const center = (rect.top + rect.bottom) / 2
        if (!list || (center >= list.top && center <= list.bottom)) rects.set(id, rect)
      }
      setShapes(arrows.flatMap((arrow) => {
        const from = rects.get(arrow.from)
        const to = rects.get(arrow.to)
        return from && to ? [{ ...arrow, ...linkCurve(from, to, origin) }] : []
      }))
    }

    function schedule() {
      cancelAnimationFrame(frame)
      frame = requestAnimationFrame(measure)
    }

    measure()
    const resizing = new ResizeObserver(schedule)
    resizing.observe(columns)
    for (const card of cards.values()) resizing.observe(card)
    columns.addEventListener('scroll', schedule, true)
    return () => {
      cancelAnimationFrame(frame)
      resizing.disconnect()
      columns.removeEventListener('scroll', schedule, true)
    }
  }, [board, arrows])

  return (
    <svg className="board-link-arrows" aria-hidden="true" data-fading={fading || undefined}>
      <defs>
        <marker id={marker} markerWidth="7" markerHeight="7" refX="6" refY="3.5" orient="auto" markerUnits="userSpaceOnUse">
          <path d="M 0 0 L 7 3.5 L 0 7 Z" />
        </marker>
      </defs>
      {shapes.map(({ path, label, kind, number }) => <g key={number} data-link-kind={kind}>
        <path className="board-link-line" d={path} markerEnd={`url(#${marker})`} />
        <circle cx={label.x} cy={label.y} r="9" />
        <text x={label.x} y={label.y} dy=".35em" textAnchor="middle">{number}</text>
      </g>)}
    </svg>
  )
}
