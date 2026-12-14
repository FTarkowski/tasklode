import { useLayoutEffect, useState } from 'react'
import type { CSSProperties, RefObject } from 'react'
import { layoutLinkArrows } from './linkArrows.ts'
import type { selectLinkArrows } from './linkArrows.ts'

type Rect = Pick<DOMRect, 'left' | 'right' | 'top' | 'bottom'>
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
    const sections = Array.from(columns.querySelectorAll<HTMLElement>(':scope > .column')).map((column) => ({
      column,
      list: column.querySelector<HTMLElement>('.cards')!,
      cards: Array.from(column.querySelectorAll<HTMLElement>('[data-card-id]')),
    }))
    const cards = new Map(sections.flatMap((section) => section.cards)
      .filter((card) => ids.has(card.dataset.cardId!))
      .map((card) => [card.dataset.cardId!, card]))
    let frame = 0
    const clearHighlight = (card: HTMLElement) => {
      delete card.dataset.linkEndpoint
      card.style.removeProperty('--link-color')
    }

    const measure = () => {
      const viewport = columns.getBoundingClientRect()
      const endpoints = new Map<string, Rect>()
      const geometry = sections.map(({ column, list, cards }) => {
        const { left, right } = column.getBoundingClientRect()
        const clip = list.getBoundingClientRect()
        const obstacles = new Map<string, Rect>()
        for (const card of cards) {
          const id = card.dataset.cardId!
          const rect = card.getBoundingClientRect()
          const top = Math.max(rect.top, clip.top)
          const bottom = Math.min(rect.bottom, clip.bottom)
          if (top >= bottom) continue
          const visible = { left: rect.left, right: rect.right, top, bottom }
          obstacles.set(id, visible)
          const center = (rect.top + rect.bottom) / 2
          if (ids.has(id) && center >= top && center <= bottom) endpoints.set(id, visible)
        }
        return { left, right, cards: obstacles }
      })
      const shapes = layoutLinkArrows(arrows, geometry, endpoints, viewport)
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
    for (const { column, list, cards } of sections) {
      resizing.observe(column)
      resizing.observe(list)
      for (const card of cards) resizing.observe(card)
    }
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
