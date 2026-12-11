import { useEffect, useId, useMemo, useRef, useState } from 'react'
import type { CSSProperties } from 'react'
import type { Board } from './api.ts'
import { clampColumnWidth, defaultColumnWidths, maxColumnWidth, minColumnWidth } from './columnWidths.ts'
import type { ColumnWidths } from './columnWidths.ts'
import { formatUpdated, localDate, taskNumber } from './cardDisplay.ts'
import { opensCard } from './cardPanel.ts'
import PriorityMark from './PriorityMark.tsx'
import StatusMark from './StatusMark.tsx'
import DueDate from './DueDate.tsx'
import { createCardFilter } from './filter.ts'
import { SortIcon } from './icons.tsx'
import { nextTableSort, sortTableCards, tableFieldLabels, tableFields } from './tableSort.ts'
import type { TableField, TableSort } from './tableSort.ts'
import { t } from './i18n/index.ts'

export default function TableView({ board, query, sort, hiddenFields, columnWidths, highlightedId, onResize, onSortChange, onClearFilter, onOpenCard }: {
  board: Board
  query: string
  sort: TableSort
  hiddenFields: string[]
  columnWidths?: ColumnWidths
  highlightedId?: string
  onResize?: (field: TableField, width: number) => void
  onSortChange: (sort: TableSort) => void
  onClearFilter: () => void
  onOpenCard: (id: string) => void
}) {
  const [selectedId, setSelectedId] = useState<string | null>(null)
  const [preview, setPreview] = useState<{ field: TableField; width: number }>()
  const drag = useRef<{ field: TableField; pointer: number; x: number; width: number } | null>(null)
  const bodyRef = useRef<HTMLTableSectionElement>(null)
  const pointerType = useRef('')
  const firstClick = useRef<string | null>(null)
  const instructionsId = useId()
  const resizeHelpId = useId()
  const today = localDate()
  const columns = useMemo(() => new Map(board.columns.map((column) => [column.id, column])), [board.columns])
  const cards = useMemo(() => {
    const matches = createCardFilter(query, board.columns, today)
    return sortTableCards(board.cards.filter(matches), board, sort)
  }, [board, query, sort, today])
  const fields = useMemo(
    () => tableFields.filter((field) => field === 'id' || field === 'title' || !hiddenFields.includes(field)),
    [hiddenFields],
  )
  const widths = { ...defaultColumnWidths, ...columnWidths }
  if (preview) widths[preview.field] = preview.width
  const tableStyle = {
    inlineSize: fields.reduce((total, field) => total + widths[field], 0),
    '--table-id-width': `${widths.id}px`,
    '--table-title-width': `${widths.title}px`,
  } as CSSProperties
  const focusId = cards.find(({ id }) => id === selectedId)?.id ?? cards[0]?.id

  useEffect(() => {
    const active = drag.current
    if (active && (!cards.length || !fields.includes(active.field) || !onResize)) {
      drag.current = null
      setPreview(undefined)
    }
  }, [cards.length, fields, onResize])

  function resize(field: TableField, width: number) {
    const next = clampColumnWidth(width)
    if (next !== (columnWidths?.[field] ?? defaultColumnWidths[field])) onResize?.(field, next)
  }

  function fitColumn(field: TableField, header: HTMLTableCellElement) {
    const table = header.closest('table')
    const column = table?.querySelectorAll('col')[header.cellIndex]
    if (!table || !column) return
    // Let the browser measure the rendered text, marks, and padding in one layout pass.
    const tableWidth = table.style.inlineSize
    column.style.removeProperty('inline-size')
    table.style.removeProperty('inline-size')
    table.classList.add('table-fitting')
    const width = header.getBoundingClientRect().width
    table.classList.remove('table-fitting')
    table.style.inlineSize = tableWidth
    column.style.inlineSize = `${widths[field]}px`
    resize(field, width)
  }

  if (cards.length === 0) {
    return (
      <div className="notice table-empty">
        <p role="status">{t('table.noMatches')}</p>
        <button type="button" onClick={onClearFilter}>{t('filter.clear')}</button>
      </div>
    )
  }

  return (
    <div className="table-scroll">
      <table className="task-table" style={tableStyle}>
        <caption className="visually-hidden">
          {t('table.caption')}
        </caption>
        <colgroup>
          {fields.map((field) => <col key={field} style={{ inlineSize: widths[field] }} />)}
        </colgroup>
        <thead>
          <tr>
            {fields.map((field) => {
              const direction = sort === field ? 'ascending' : sort === `-${field}` ? 'descending' : undefined
              const label = tableFieldLabels[field]
              return (
                <th key={field} scope="col" aria-sort={direction}>
                  <button type="button" title={label} onClick={() => onSortChange(nextTableSort(sort, field))}>
                    <span>{label}</span> <SortIcon direction={direction} />
                  </button>
                  {onResize && <span
                    className="table-resize"
                    role="separator"
                    tabIndex={0}
                    aria-label={t('table.resize', { field: label })}
                    aria-describedby={resizeHelpId}
                    title={t('table.resizeHelp')}
                    aria-orientation="vertical"
                    aria-valuemin={minColumnWidth}
                    aria-valuemax={maxColumnWidth}
                    aria-valuenow={widths[field]}
                    aria-valuetext={t('table.width', { width: widths[field] })}
                    onPointerDown={(event) => {
                      if (event.button !== 0 || drag.current) return
                      drag.current = { field, pointer: event.pointerId, x: event.clientX, width: widths[field] }
                      event.currentTarget.focus({ preventScroll: true })
                      event.currentTarget.setPointerCapture(event.pointerId)
                    }}
                    onPointerMove={(event) => {
                      const start = drag.current
                      if (start?.pointer !== event.pointerId) return
                      const width = clampColumnWidth(start.width + event.clientX - start.x)
                      setPreview({ field, width })
                    }}
                    onPointerUp={(event) => {
                      const start = drag.current
                      if (start?.pointer !== event.pointerId) return
                      drag.current = null
                      setPreview(undefined)
                      resize(field, start.width + event.clientX - start.x)
                    }}
                    onLostPointerCapture={(event) => {
                      if (drag.current?.pointer !== event.pointerId) return
                      drag.current = null
                      setPreview(undefined)
                    }}
                    onDoubleClick={(event) => fitColumn(field, event.currentTarget.parentElement as HTMLTableCellElement)}
                    onKeyDown={(event) => {
                      if (drag.current) return
                      if (event.key === 'ArrowLeft' || event.key === 'ArrowRight') {
                        event.preventDefault()
                        resize(field, widths[field] + (event.key === 'ArrowLeft' ? -8 : 8))
                      } else if (event.key === 'Enter') {
                        event.preventDefault()
                        fitColumn(field, event.currentTarget.parentElement as HTMLTableCellElement)
                      }
                    }}
                  />}
                </th>
              )
            })}
          </tr>
        </thead>
        <tbody
          ref={bodyRef}
          onPointerDown={(event) => { pointerType.current = event.pointerType }}
        >
          {cards.map((card, index) => {
            const column = columns.get(card.status)
            const assignees = card.assignees.join(', ')
            const tags = card.tags.join(', ')
            return (
              <tr
                key={card.id}
                className={highlightedId === card.id ? 'highlighted-card' : undefined}
                aria-selected={selectedId === card.id}
                onClick={(event) => {
                  const open = opensCard(event.detail, pointerType.current, matchMedia('(pointer: coarse)').matches, firstClick.current === card.id)
                  firstClick.current = !open && event.detail === 1 ? card.id : null
                  setSelectedId(card.id)
                  event.currentTarget.querySelector('button')?.focus({ preventScroll: true })
                  if (open) onOpenCard(card.id)
                }}
              >
                <td title={card.id}>{taskNumber(card.id)}</td>
                <td>
                  <button
                    className="table-task-title"
                    type="button"
                    data-card-id={card.id}
                    title={card.title}
                    tabIndex={focusId === card.id ? 0 : -1}
                    aria-haspopup="dialog"
                    aria-describedby={instructionsId}
                    onKeyDown={(event) => {
                      if (event.key !== 'ArrowUp' && event.key !== 'ArrowDown') return
                      event.preventDefault()
                      const next = index + (event.key === 'ArrowUp' ? -1 : 1)
                      const target = cards[next]
                      if (!target) return
                      firstClick.current = null
                      setSelectedId(target.id)
                      const button = bodyRef.current?.rows[next]?.querySelector('button')
                      button?.focus({ preventScroll: true })
                      button?.scrollIntoView({ block: 'nearest', inline: 'nearest' })
                    }}
                  >
                    {card.title}
                  </button>
                </td>
                {!hiddenFields.includes('area') && <td title={card.area ?? undefined}>{card.area}</td>}
                {!hiddenFields.includes('status') && (
                  <td title={column?.name ?? card.status}>
                    <StatusMark name={column?.name ?? card.status} color={column?.color} />
                  </td>
                )}
                {!hiddenFields.includes('priority') && (
                  <td title={card.priority ?? undefined}>
                    {card.priority && (
                      <PriorityMark priority={card.priority} live />
                    )}
                  </td>
                )}
                {!hiddenFields.includes('assignees') && <td title={assignees || undefined}>{assignees}</td>}
                {!hiddenFields.includes('tags') && <td title={tags || undefined}>{tags}</td>}
                {!hiddenFields.includes('due') && <td title={card.due ?? undefined}>{card.due && <DueDate due={card.due} today={today} />}</td>}
                {!hiddenFields.includes('updated') && (
                  <td title={card.updated ?? undefined}>{card.updated && (
                    <time dateTime={card.updated} title={card.updated}>{formatUpdated(card.updated)}</time>
                  )}</td>
                )}
              </tr>
            )
          })}
        </tbody>
      </table>
      <p id={instructionsId} className="visually-hidden">
        {t('table.instructions')}
      </p>
      <p id={resizeHelpId} className="visually-hidden">{t('table.resizeHelp')}</p>
    </div>
  )
}
