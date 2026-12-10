import { Fragment, useEffect, useState } from 'react'
import { getBoard, getBoards } from './api.ts'
import type { Board, BoardSummary, Card } from './api.ts'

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

function TaskCard({ card, today }: { card: Card; today: string }) {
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
    <li className="card">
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

function BoardView({ boardId }: { boardId: string }) {
  const [result, setResult] = useState<LoadResult<Board> | null>(null)

  useEffect(() => {
    const controller = new AbortController()
    const { signal } = controller
    getBoard(boardId, signal).then(
      (data) => {
        if (!signal.aborted) setResult({ data })
      },
      (error: unknown) => {
        if (!signal.aborted) setResult({ error: errorMessage(error) })
      },
    )
    return () => controller.abort()
  }, [boardId])

  if (result === null) return <p className="notice" role="status">Loading board…</p>
  if ('error' in result) {
    return <p className="notice error" role="alert">Could not load board. {result.error}</p>
  }

  const board = result.data
  const cardsByStatus = new Map<string, Card[]>()
  for (const card of board.cards) {
    const cards = cardsByStatus.get(card.status)
    if (cards) cards.push(card)
    else cardsByStatus.set(card.status, [card])
  }
  const today = localDate()

  return (
    <>
      {board.invalid.length > 0 && (
        <section className="problems" aria-labelledby="problems-heading">
          <h2 id="problems-heading">Invalid files ({board.invalid.length}, read-only)</h2>
          <ul aria-labelledby="problems-heading" tabIndex={0}>
            {board.invalid.map(({ path, error }, index) => (
              <li key={`${path}-${index}`}>
                <code>{path}</code> · <span>{error}</span>
              </li>
            ))}
          </ul>
        </section>
      )}
      {board.columns.length === 0 ? (
        <p className="notice">This board has no columns.</p>
      ) : (
        <div className="columns" role="region" aria-label={`Board columns: ${board.id}`} tabIndex={0}>
          {board.columns.map((status) => {
            const cards = cardsByStatus.get(status) ?? []
            const complete = /^(done|complete|completed|closed|resolved|cancelled|canceled)$/i.test(status.trim())

            return (
              <section className="column" data-complete={complete} key={status}>
                <header className="column-heading">
                  <span className="status-dot" aria-hidden="true" />
                  <h2>{status}</h2>
                  <span className="count">
                    {cards.length}
                    <span className="visually-hidden">{cards.length === 1 ? ' task' : ' tasks'}</span>
                  </span>
                </header>
                {cards.length > 0 && (
                  <ul className="cards" role="list" aria-label={`${status} tasks`} tabIndex={0}>
                    {cards.map((card) => <TaskCard key={card.path} card={card} today={today} />)}
                  </ul>
                )}
              </section>
            )
          })}
        </div>
      )}
    </>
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
      <select
        aria-label="Theme"
        value={theme}
        onChange={(event) => {
          setTheme(event.target.value)
          applyPreference('theme', event.target.value)
        }}
      >
        <option value="tasklode">Tasklode</option>
        <option value="github">GitHub</option>
      </select>
      <select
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
      </select>
    </>
  )
}

export default function App() {
  const [result, setResult] = useState<{ reload: number; value: LoadResult<BoardSummary[]> } | null>(null)
  const [preferredBoardId, setPreferredBoardId] = useState<string>()
  const [reload, setReload] = useState(0)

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
  const selectedBoard = options.find(({ id }) => id === preferredBoardId) ?? options[0]

  return (
    <main>
      <header className="toolbar">
        <h1>Tasklode</h1>
        <div className="controls">
          {options.length > 1 && (
            <select
              aria-label="Board"
              value={selectedBoard?.id}
              onChange={(event) => setPreferredBoardId(event.target.value)}
            >
              {options.map(({ id }) => <option key={id} value={id}>{id}</option>)}
            </select>
          )}
          <ThemeControls />
          <button type="button" onClick={() => setReload((count) => count + 1)}>Reload</button>
        </div>
      </header>

      {boards === null && <p className="notice" role="status">Loading boards…</p>}
      {boards && 'error' in boards && (
        <p className="notice error" role="alert">Could not load boards. {boards.error}</p>
      )}
      {boards && 'data' in boards && !selectedBoard && <p className="notice">No boards found.</p>}
      {selectedBoard && <BoardView key={`${selectedBoard.id}-${reload}`} boardId={selectedBoard.id} />}
    </main>
  )
}
