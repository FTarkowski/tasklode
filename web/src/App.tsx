import { useEffect, useState } from 'react'
import { getBoard, getBoards } from './api.ts'
import type { Board, BoardSummary, Card } from './api.ts'

type LoadResult<T> = { data: T } | { error: string }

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

  return (
    <li className="card">
      <div className="card-heading">
        <span className="card-id">{card.id}</span>
        {card.priority !== null && (
          <span className="priority" data-priority={card.priority}>{card.priority} priority</span>
        )}
      </div>
      <h4>{card.title}</h4>
      {card.assignees.length > 0 && (
        <p className="assignees">{card.assignees.join(', ')}</p>
      )}
      {card.tags.length > 0 && (
        <ul className="tags" role="list" aria-label="Tags">
          {card.tags.map((tag, index) => <li key={index}>{tag}</li>)}
        </ul>
      )}
      {card.due !== null && (
        <p className={overdue ? 'due overdue' : 'due'}>
          {overdue ? 'Overdue' : 'Due'} <time dateTime={card.due}>{card.due}</time>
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
      <h2 className="board-title">{board.id}</h2>
      {board.columns.length === 0 ? (
        <p className="notice">This board has no columns.</p>
      ) : (
        <div className="columns" role="region" aria-label="Board columns" tabIndex={0}>
          {board.columns.map((status) => {
            const cards = cardsByStatus.get(status) ?? []

            return (
              <section className="column" key={status}>
                <header className="column-heading">
                  <h3>{status}</h3>
                  <span className="count">{cards.length} {cards.length === 1 ? 'task' : 'tasks'}</span>
                </header>
                {cards.length > 0 && (
                  <ul className="cards" role="list">
                    {cards.map((card) => <TaskCard key={card.path} card={card} today={today} />)}
                  </ul>
                )}
              </section>
            )
          })}
        </div>
      )}
      {board.invalid.length > 0 && (
        <section className="problems" aria-labelledby="problems-heading">
          <h3 id="problems-heading">Read-only file problems</h3>
          <ul>
            {board.invalid.map(({ path, error }, index) => (
              <li key={`${path}-${index}`}>
                <code>{path}</code>
                <p>{error}</p>
              </li>
            ))}
          </ul>
        </section>
      )}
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
            <label>
              Board
              <select
                value={selectedBoard?.id}
                onChange={(event) => setPreferredBoardId(event.target.value)}
              >
                {options.map(({ id }) => <option key={id} value={id}>{id}</option>)}
              </select>
            </label>
          )}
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
