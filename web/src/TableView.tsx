import { useId, useMemo, useRef, useState } from 'react'
import type { Board } from './api.ts'
import { formatUpdated, localDate, statusStyle, syncPriorityPulse, taskNumber } from './cardDisplay.ts'
import { opensCard } from './cardPanel.ts'
import DueDate from './DueDate.tsx'
import { createCardFilter } from './filter.ts'
import { SortIcon } from './icons.tsx'
import { nextTableSort, sortTableCards, tableFieldLabels, tableFields } from './tableSort.ts'
import type { TableSort } from './tableSort.ts'

export default function TableView({ board, query, sort, hiddenFields, highlightedId, onSortChange, onClearFilter, onOpenCard }: {
  board: Board
  query: string
  sort: TableSort
  hiddenFields: string[]
  highlightedId?: string
  onSortChange: (sort: TableSort) => void
  onClearFilter: () => void
  onOpenCard: (id: string) => void
}) {
  const [selectedId, setSelectedId] = useState<string | null>(null)
  const bodyRef = useRef<HTMLTableSectionElement>(null)
  const pointerType = useRef('')
  const firstClick = useRef<string | null>(null)
  const instructionsId = useId()
  const today = localDate()
  const columns = useMemo(() => new Map(board.columns.map((column) => [column.id, column])), [board.columns])
  const cards = useMemo(() => {
    const matches = createCardFilter(query, board.columns, today)
    return sortTableCards(board.cards.filter(matches), board, sort)
  }, [board, query, sort, today])
  const fields = tableFields.filter((field) => field === 'id' || field === 'title' || !hiddenFields.includes(field))
  const focusId = cards.find(({ id }) => id === selectedId)?.id ?? cards[0]?.id

  if (cards.length === 0) {
    return (
      <div className="notice table-empty">
        <p role="status">No tasks match the filter</p>
        <button type="button" onClick={onClearFilter}>Clear filter</button>
      </div>
    )
  }

  return (
    <div className="table-scroll">
      <table className="task-table">
        <caption className="visually-hidden">
          Tasks. Sort using the column headers.
        </caption>
        <colgroup>
          {fields.map((field) => <col key={field} className={`table-col-${field}`} />)}
        </colgroup>
        <thead>
          <tr>
            {fields.map((field) => {
              const direction = sort === field ? 'ascending' : sort === `-${field}` ? 'descending' : undefined
              return (
                <th key={field} scope="col" aria-sort={direction}>
                  <button type="button" onClick={() => onSortChange(nextTableSort(sort, field))}>
                    {tableFieldLabels[field]} <SortIcon direction={direction} />
                  </button>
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
                    <span className="status-dot" aria-hidden="true" style={statusStyle(column?.color ?? null)} />
                    {column?.name ?? card.status}
                  </td>
                )}
                {!hiddenFields.includes('priority') && (
                  <td title={card.priority ?? undefined}>
                    {card.priority && (
                      <span className="priority" data-priority={card.priority} onAnimationStart={syncPriorityPulse}>{card.priority}</span>
                    )}
                  </td>
                )}
                {!hiddenFields.includes('assignees') && <td title={assignees || undefined}>{assignees}</td>}
                {!hiddenFields.includes('tags') && <td title={tags || undefined}>{tags}</td>}
                {!hiddenFields.includes('due') && <td>{card.due && <DueDate due={card.due} today={today} />}</td>}
                {!hiddenFields.includes('updated') && (
                  <td>{card.updated && (
                    <time dateTime={card.updated} title={card.updated}>{formatUpdated(card.updated)}</time>
                  )}</td>
                )}
              </tr>
            )
          })}
        </tbody>
      </table>
      <p id={instructionsId} className="visually-hidden">
        Use the up and down arrow keys to select a task. Press Enter to open it.
      </p>
    </div>
  )
}
