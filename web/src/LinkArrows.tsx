import { useLayoutEffect, useState } from 'react'
import type { CSSProperties, RefObject } from 'react'
import { layoutLinkArrows } from './linkArrows.ts'
import type { selectLinkArrows } from './linkArrows.ts'

type Arrow = ReturnType<typeof selectLinkArrows>[number] & { color: string }

export default function LinkArrows({ board, arrows, fading }: {
  board: RefObject<HTMLDivElement | null>
  arrows: Arrow[]
  fading: boolean
}) {
  const [shapes, setShapes] = useState<ReturnType<typeof layoutLinkArrows<Arrow>>>([])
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
    const clearHighlight = (card: HTMLElement) => {
      delete card.dataset.linkEndpoint
      card.style.removeProperty('--link-color')
    }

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
      const shapes = layoutLinkArrows(arrows, rects, origin)
      const sources = new Map<string, string>()
      const targets = new Map<string, string>()
      for (const { from, to, color } of shapes) {
        sources.set(from, color)
        if (!targets.has(to)) targets.set(to, color)
      }
      for (const [id, card] of cards) {
        const target = targets.get(id)
        const color = target ?? sources.get(id)
        if (color) {
          card.dataset.linkEndpoint = target ? 'target' : 'source'
          card.style.setProperty('--link-color', color)
        } else clearHighlight(card)
      }
      setShapes(shapes)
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
      for (const card of cards.values()) clearHighlight(card)
    }
  }, [board, arrows])

  return (
    <svg className="board-link-arrows" aria-hidden="true" data-fading={fading || undefined}>
      {shapes.map(({ from, to, path, headOutline, headFill, label, kind, number, color }) => <g
        key={`${from}:${to}:${kind}`} data-link-kind={kind} style={{ '--link-color': color } as CSSProperties}>
        <path className="board-link-line" d={path} pathLength={kind === 'waiting' ? 1 : undefined} />
        <g className="board-link-head">
          <polygon points={headOutline} />
          <polygon points={headFill} />
        </g>
        <g className="board-link-number">
          <circle cx={label.x} cy={label.y} r="9" />
          <text x={label.x} y={label.y} dy=".35em" textAnchor="middle">{number}</text>
        </g>
      </g>)}
    </svg>
  )
}
