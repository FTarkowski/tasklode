import { Fragment, useLayoutEffect, useRef, useState } from 'react'
import type { CSSProperties } from 'react'
import { archiveColumn, deleteStatus, moveStatus } from './api.ts'
import type { Board, BoardColumn as Column, Card, MoveDirection } from './api.ts'
import ActionMenu from './ActionMenu.tsx'
import ColumnEditor from './ColumnEditor.tsx'
import EditorDialog from './EditorDialog.tsx'
import { createCardFilter } from './filter.ts'
import { MoreIcon, PlusIcon } from './icons.tsx'
import TaskEditor from './TaskEditor.tsx'

const dueDateFormat = new Intl.DateTimeFormat('en-US', {
  month: 'short',
  day: 'numeric',
  timeZone: 'UTC',
})

function localDate(): string {
  const date = new Date()
  const month = String(date.getMonth() + 1).padStart(2, '0')
  const day = String(date.getDate()).padStart(2, '0')
  return `${date.getFullYear()}-${month}-${day}`
}

function TaskCard({ card, today, index, highlighted }: {
  card: Card
  today: string
  index: number
  highlighted: boolean
}) {
  const overdue = card.due !== null && card.due < today
  const dueDate = card.due ? new Date(`${card.due}T00:00:00Z`) : null
  const details = [
    { key: 'assignees', content: card.assignees.join(', ') },
    { key: 'tags', content: card.tags.join(', ') },
    {
      key: 'due',
      content: card.due && (
        <span className={overdue ? 'overdue' : undefined}>
          {overdue && 'Overdue '}
          <time dateTime={card.due} title={card.due}>
            {dueDate && Number.isFinite(dueDate.getTime()) ? dueDateFormat.format(dueDate) : card.due}
          </time>
        </span>
      ),
    },
  ].filter(({ content }) => content)

  return (
    <li className={highlighted ? 'card highlighted-card' : 'card'} style={{ animationDelay: `${Math.min(index, 6) * 8}ms` }}>
      <div className="card-heading">
        <span className="card-id">
          <span className="status-dot" aria-hidden="true" />
          {card.id}
        </span>
        {card.priority && (
          <span className="priority" data-priority={card.priority}>
            <span className="visually-hidden">Priority: </span>
            {card.priority}
          </span>
        )}
      </div>
      <h3>{card.title}</h3>
      {details.length > 0 && (
        <p className="card-details">
          {details.map(({ key, content }, index) => (
            <Fragment key={key}>
              {index > 0 && ' · '}
              {content}
            </Fragment>
          ))}
        </p>
      )}
    </li>
  )
}

function BoardColumn({
  board, column, index, cards, matches, today, highlightedId, onSaved, onHide, removalFocus,
}: {
  board: Board
  column: Column
  index: number
  cards: Card[]
  matches: (card: Card) => boolean
  today: string
  highlightedId?: string
  onSaved: (createdId?: string) => void
  onHide: () => void
  removalFocus: () => HTMLElement | null
}) {
  const [dialog, setDialog] = useState<{ kind: 'edit' | 'task' | 'archive' | 'delete'; trigger: HTMLButtonElement }>()
  const [moving, setMoving] = useState(false)
  const [moveError, setMoveError] = useState<string>()
  const moveTrigger = useRef<HTMLButtonElement>(null)
  const visibleCards = cards.filter(matches)
  const count = visibleCards.length
  const { limit, name } = column
  const color = column.color ?? 'gray'
  const status = color.startsWith('#') ? color : `var(--color-${color})`
  const overLimit = limit !== null && count > limit

  useLayoutEffect(() => {
    if (document.activeElement === document.body) moveTrigger.current?.focus({ preventScroll: true })
    moveTrigger.current = null
  }, [index])

  async function move(direction: MoveDirection, trigger: HTMLButtonElement) {
    if (moving) return
    setMoving(true)
    setMoveError(undefined)
    try {
      await moveStatus(column.id, direction)
      moveTrigger.current = trigger
      onSaved()
    } catch (failure) {
      setMoveError(failure instanceof Error ? failure.message : 'Could not move column.')
    } finally {
      setMoving(false)
    }
  }

  return (
    <section className="column" style={{ '--status': status } as CSSProperties}>
      <header className="column-heading">
        <div className="column-title">
          <span className="status-dot" aria-hidden="true" />
          <h2 title={name}>{name}</h2>
          <span className={overLimit ? 'count over-limit' : 'count'}>
            {count}
            {limit === null ? (
              <span className="visually-hidden">{count === 1 ? ' task' : ' tasks'}</span>
            ) : (
              <>
                <span aria-hidden="true">/{limit}</span>
                <span className="visually-hidden"> of {limit} tasks{overLimit && ', over limit'}</span>
              </>
            )}
          </span>
          <div className="column-actions">
            <ActionMenu
              label={`Actions for column: ${name}`}
              className="icon-button"
              groups={[
                { label: 'Column', actions: [
                  { label: 'Edit details', run: (trigger) => setDialog({ kind: 'edit', trigger }) },
                  { label: 'Hide from view', run: onHide },
                  { label: 'Delete', danger: true, run: (trigger) => setDialog({ kind: 'delete', trigger }) },
                ] },
                { label: 'Items', actions: [
                  { label: 'Archive all', disabled: cards.length === 0, run: (trigger) => setDialog({ kind: 'archive', trigger }) },
                ] },
                { label: 'Position', actions: [
                  { label: 'Move left', disabled: moving || index === 0, run: (trigger) => void move('left', trigger) },
                  { label: 'Move right', disabled: moving || index === board.columns.length - 1, run: (trigger) => void move('right', trigger) },
                ] },
              ]}
            >
              <MoreIcon />
            </ActionMenu>
            <button
              className="icon-button"
              type="button"
              aria-haspopup="dialog"
              aria-label={`Add task to ${name}`}
              title={`Add task to ${name}`}
              onClick={(event) => setDialog({ kind: 'task', trigger: event.currentTarget })}
            >
              <PlusIcon />
            </button>
          </div>
        </div>
        {column.description && (
          <p className="column-description" title={column.description}>{column.description}</p>
        )}
        {moveError && <p className="editor-error" role="alert">{moveError}</p>}
      </header>
      {count > 0 && (
        <ul className="cards" role="list" aria-label={`${name} tasks`}>
          {visibleCards.map((card, cardIndex) => (
            <TaskCard key={card.path} card={card} today={today} index={cardIndex} highlighted={card.id === highlightedId} />
          ))}
        </ul>
      )}
      {dialog?.kind === 'edit' && (
        <ColumnEditor column={column} trigger={dialog.trigger} onSaved={onSaved} onClose={() => setDialog(undefined)} />
      )}
      {dialog?.kind === 'task' && (
        <TaskEditor board={board} column={column} trigger={dialog.trigger} onCreated={onSaved} onClose={() => setDialog(undefined)} />
      )}
      {dialog?.kind === 'archive' && (
        <EditorDialog
          trigger={dialog.trigger}
          title="Archive all tasks?"
          description={`Archive ${cards.length} ${cards.length === 1 ? 'task' : 'tasks'} in ${name}?`}
          submitLabel="Archive all"
          pendingLabel="Archiving…"
          onSubmit={async () => {
            await archiveColumn(board.id, column.id)
            onSaved()
          }}
          onClose={() => setDialog(undefined)}
        />
      )}
      {dialog?.kind === 'delete' && (
        <EditorDialog
          trigger={dialog.trigger}
          title="Delete column?"
          description={`Delete the ${name} column?`}
          submitLabel="Delete column"
          pendingLabel="Deleting…"
          danger
          onSubmit={async () => {
            await deleteStatus(column.id)
            onSaved()
          }}
          onClose={() => setDialog(undefined)}
          afterSubmitFocus={removalFocus}
        />
      )}
    </section>
  )
}

export default function BoardView({
  board, query, hidden, highlightedId, onSaved, onHide, removalFocus,
}: {
  board: Board
  query: string
  hidden: string[]
  highlightedId?: string
  onSaved: (createdId?: string) => void
  onHide: (id: string) => void
  removalFocus: () => HTMLElement | null
}) {
  const [addTrigger, setAddTrigger] = useState<HTMLButtonElement>()
  const cardsByStatus = new Map<string, Card[]>()
  for (const card of board.cards) {
    const cards = cardsByStatus.get(card.status)
    if (cards) cards.push(card)
    else cardsByStatus.set(card.status, [card])
  }
  const today = localDate()
  const matches = createCardFilter(query, board.columns, today)

  return (
    <div className="columns" role="region" aria-label={`Board columns: ${board.id}`}>
      {board.columns.map((column, index) => !hidden.includes(column.id) && (
        <BoardColumn
          key={column.id}
          board={board}
          column={column}
          index={index}
          cards={cardsByStatus.get(column.id) ?? []}
          matches={matches}
          today={today}
          highlightedId={highlightedId}
          onSaved={onSaved}
          onHide={() => onHide(column.id)}
          removalFocus={removalFocus}
        />
      ))}
      <button
        className="add-column"
        type="button"
        aria-haspopup="dialog"
        onClick={(event) => setAddTrigger(event.currentTarget)}
      >
        <PlusIcon /> Add column
      </button>
      {addTrigger && (
        <ColumnEditor trigger={addTrigger} onSaved={onSaved} onClose={() => setAddTrigger(undefined)} />
      )}
    </div>
  )
}
