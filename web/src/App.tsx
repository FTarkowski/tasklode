import { Fragment, useEffect, useId, useState } from 'react'
import type { CSSProperties, SelectHTMLAttributes } from 'react'
import { getBoard, getBoards } from './api.ts'
import type { Board, BoardSummary, Card } from './api.ts'
import ColumnEditor from './ColumnEditor.tsx'
import { AlertIcon, ChevronDownIcon, ReloadIcon } from './icons.tsx'

type LoadResult<T> = { data: T } | { error: string }

const dueDateFormat = new Intl.DateTimeFormat('en-US', {
  month: 'short',
  day: 'numeric',
  timeZone: 'UTC',
})

function errorMessage(error: unknown): string {
  return error instanceof Error ? error.message : 'An unexpected error occurred.'
}

function localDate(): string {
  const date = new Date()
  const month = String(date.getMonth() + 1).padStart(2, '0')
  const day = String(date.getDate()).padStart(2, '0')
  return `${date.getFullYear()}-${month}-${day}`
}

function TaskCard({ card, today, index }: { card: Card; today: string; index: number }) {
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
    <li className="card" style={{ animationDelay: `${Math.min(index, 6) * 8}ms` }}>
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

function BoardView({ board, onStatusSaved }: { board: Board; onStatusSaved: () => void }) {
  if (board.columns.length === 0) return <p className="notice">This board has no columns.</p>

  const cardsByStatus = new Map<string, Card[]>()
  for (const card of board.cards) {
    const cards = cardsByStatus.get(card.status)
    if (cards) cards.push(card)
    else cardsByStatus.set(card.status, [card])
  }
  const today = localDate()

  return (
    <div className="columns" role="region" aria-label={`Board columns: ${board.id}`} tabIndex={0}>
      {board.columns.map((column) => {
        const cards = cardsByStatus.get(column.id) ?? []
        const color = column.color ?? 'gray'
        const status = color.startsWith('#') ? color : `var(--color-${color})`

        return (
          <section className="column" key={column.id} style={{ '--status': status } as CSSProperties}>
            <header className="column-heading">
              <div className="column-title">
                <span className="status-dot" aria-hidden="true" />
                <h2>{column.name}</h2>
                <span className="count">
                  {cards.length}
                  <span className="visually-hidden">{cards.length === 1 ? ' task' : ' tasks'}</span>
                </span>
                <ColumnEditor column={column} onSaved={onStatusSaved} />
              </div>
              {column.description && (
                <p className="column-description" title={column.description}>{column.description}</p>
              )}
            </header>
            {cards.length > 0 && (
              <ul className="cards" role="list" aria-label={`${column.name} tasks`} tabIndex={0}>
                {cards.map((card, index) => <TaskCard key={card.path} card={card} today={today} index={index} />)}
              </ul>
            )}
          </section>
        )
      })}
    </div>
  )
}

function ToolbarSelect(props: SelectHTMLAttributes<HTMLSelectElement>) {
  return (
    <div className="select-control">
      <select {...props} />
      <ChevronDownIcon />
    </div>
  )
}

function ThemeControls() {
  const root = document.documentElement
  const [theme, setTheme] = useState(() => root.dataset.theme ?? 'tasklode')
  const [mode, setMode] = useState(() => root.dataset.mode ?? 'system')

  function applyPreference(name: 'theme' | 'mode', value: string) {
    root.dataset[name] = value
    try {
      localStorage.setItem(`tasklode-${name}`, value)
    } catch {
      // The preference still applies for this page.
    }
  }

  return (
    <>
      <ToolbarSelect
        aria-label="Theme"
        value={theme}
        onChange={(event) => {
          setTheme(event.target.value)
          applyPreference('theme', event.target.value)
        }}
      >
        <option value="tasklode">Tasklode</option>
        <option value="github">GitHub</option>
      </ToolbarSelect>
      <ToolbarSelect
        aria-label="Color mode"
        value={mode}
        onChange={(event) => {
          setMode(event.target.value)
          applyPreference('mode', event.target.value)
        }}
      >
        <option value="system">System</option>
        <option value="dark">Dark</option>
        <option value="light">Light</option>
      </ToolbarSelect>
    </>
  )
}

export default function App() {
  const [result, setResult] = useState<{ reload: number; value: LoadResult<BoardSummary[]> } | null>(null)
  const [preferredBoardId, setPreferredBoardId] = useState<string>()
  const [reload, setReload] = useState(0)
  const [refresh, setRefresh] = useState(0)
  const [boardResult, setBoardResult] = useState<{ id: string; reload: number; data?: Board; error?: string } | null>(null)
  const [showProblems, setShowProblems] = useState(false)
  const problemsId = useId()
  const problemsHeadingId = useId()

  useEffect(() => {
    const controller = new AbortController()
    const { signal } = controller
    getBoards(signal).then(
      (data) => {
        if (!signal.aborted) setResult({ reload, value: { data } })
      },
      (error: unknown) => {
        if (!signal.aborted) setResult({ reload, value: { error: errorMessage(error) } })
      },
    )
    return () => controller.abort()
  }, [reload])

  const boards = result?.reload === reload ? result.value : null
  const options = boards && 'data' in boards ? boards.data : []
  const boardId = (options.find(({ id }) => id === preferredBoardId) ?? options[0])?.id

  useEffect(() => {
    if (boardId === undefined) return

    const controller = new AbortController()
    const { signal } = controller
    getBoard(boardId, signal).then(
      (data) => {
        if (!signal.aborted) setBoardResult({ id: boardId, reload, data })
      },
      (failure: unknown) => {
        if (signal.aborted) return
        setBoardResult((previous) => ({
          id: boardId,
          reload,
          data: previous?.id === boardId && previous.reload === reload ? previous.data : undefined,
          error: errorMessage(failure),
        }))
      },
    )
    return () => controller.abort()
  }, [boardId, reload, refresh])

  const currentBoard = boardResult?.id === boardId && boardResult?.reload === reload ? boardResult : null
  const board = currentBoard?.data
  const invalidFiles = board?.invalid ?? []

  return (
    <main>
      <header className="toolbar">
        <h1>Tasklode</h1>
        <div className="controls">
          {options.length > 1 && (
            <ToolbarSelect
              aria-label="Board"
              value={boardId}
              onChange={(event) => {
                setPreferredBoardId(event.target.value)
                setBoardResult(null)
                setShowProblems(false)
              }}
            >
              {options.map(({ id }) => <option key={id} value={id}>{id}</option>)}
            </ToolbarSelect>
          )}
          <ThemeControls />
          <button
            className="icon-button"
            type="button"
            aria-label="Reload board"
            title="Reload board"
            onClick={() => {
              setReload((count) => count + 1)
              setShowProblems(false)
            }}
          >
            <ReloadIcon />
          </button>
          {invalidFiles.length > 0 && (
            <button
              className="problems-toggle"
              type="button"
              aria-label={`Invalid files (${invalidFiles.length})`}
              aria-expanded={showProblems}
              aria-controls={problemsId}
              title="Invalid files"
              onClick={() => setShowProblems((expanded) => !expanded)}
            >
              <AlertIcon />
              {invalidFiles.length}
            </button>
          )}
        </div>
        {invalidFiles.length > 0 && (
          <section className="problems" id={problemsId} aria-labelledby={problemsHeadingId} hidden={!showProblems}>
            <h2 id={problemsHeadingId}>Invalid files are read-only until fixed.</h2>
            <ul aria-labelledby={problemsHeadingId} tabIndex={0}>
              {invalidFiles.map(({ path, error }, index) => (
                <li key={`${path}-${index}`}>
                  <code>{path}</code> · <span>{error}</span>
                </li>
              ))}
            </ul>
          </section>
        )}
      </header>

      {boards === null && <p className="notice" role="status">Loading boards…</p>}
      {boards && 'error' in boards && (
        <p className="notice error" role="alert">Could not load boards. {boards.error}</p>
      )}
      {boards && 'data' in boards && boardId === undefined && <p className="notice">No boards found.</p>}
      {boardId !== undefined && !currentBoard && <p className="notice" role="status">Loading board…</p>}
      {currentBoard?.error && (
        <p className="notice error" role="alert">Could not load board. {currentBoard.error}</p>
      )}
      {board && <BoardView key={board.id} board={board} onStatusSaved={() => setRefresh((count) => count + 1)} />}
    </main>
  )
}
