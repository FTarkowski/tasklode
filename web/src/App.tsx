import { useEffect, useId, useLayoutEffect, useMemo, useRef, useState } from 'react'
import type { SelectHTMLAttributes } from 'react'
import { getBoard, getBoards, moveCard } from './api.ts'
import type { Board, BoardSummary, CardMove } from './api.ts'
import ActionMenu from './ActionMenu.tsx'
import BoardView from './BoardView.tsx'
import CardPanel from './CardPanel.tsx'
import { withUrlParam } from './cardPanel.ts'
import { applyCardMove } from './cardMove.ts'
import { AlertIcon, ChevronDownIcon, LockIcon, ReloadIcon, SearchIcon } from './icons.tsx'

type LoadResult<T> = { data: T } | { error: string }

const lockStorageKey = 'tasklode-edit-locked'

function errorMessage(error: unknown): string {
  return error instanceof Error ? error.message : 'An unexpected error occurred.'
}

function hiddenStorageKey(boardId: string): string {
  return `tasklode-hidden-columns:${boardId}`
}

function storedHiddenColumns(boardId: string): string[] {
  try {
    const stored: unknown = JSON.parse(localStorage.getItem(hiddenStorageKey(boardId)) ?? '[]')
    return Array.isArray(stored) ? stored.filter((id): id is string => typeof id === 'string') : []
  } catch {
    return []
  }
}

function queryFromUrl(): string {
  return new URLSearchParams(location.search).get('q') ?? ''
}

function storedEditLock(): boolean {
  try {
    return localStorage.getItem(lockStorageKey) === 'true'
  } catch {
    return false
  }
}

function ReloadButton({ loading, onClick }: { loading: boolean; onClick: () => void }) {
  const [finishing, setFinishing] = useState(loading)

  return (
    <button
      className="icon-button reload-button"
      type="button"
      aria-label="Reload board"
      title="Reload board"
      aria-busy={loading}
      data-animating={loading || finishing}
      onClick={onClick}
      onAnimationStart={() => setFinishing(true)}
      onAnimationIteration={() => {
        if (!loading) setFinishing(false)
      }}
    >
      <ReloadIcon />
    </button>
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
  const [preferredBoardId, setPreferredBoardId] = useState(() => new URLSearchParams(location.search).get('board'))
  const [reload, setReload] = useState(0)
  const [refresh, setRefresh] = useState(0)
  const [boardResult, setBoardResult] = useState<{
    id: string; reload: number; refresh: number; data?: Board; error?: string
  } | null>(null)
  const [editLocked, setEditLocked] = useState(storedEditLock)
  const [pendingMove, setPendingMove] = useState<{ boardId: string; move: CardMove } | null>(null)
  const pendingMoveRef = useRef(false)
  const [moveError, setMoveError] = useState<{ boardId: string; message: string } | null>(null)
  const [showProblems, setShowProblems] = useState(false)
  const [query, setQuery] = useState(queryFromUrl)
  const [cardId, setCardId] = useState(() => new URLSearchParams(location.search).get('card'))
  const previouslyOpen = useRef<string | null>(null)
  const closingCard = useRef(false)
  const [hiddenByBoard, setHiddenByBoard] = useState(() => new Map<string, string[]>())
  const [highlighted, setHighlighted] = useState<{ boardId: string; id: string } | null>(null)
  const filterRef = useRef<HTMLInputElement>(null)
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

  const boards = result?.value ?? null
  const options = boards && 'data' in boards ? boards.data : []
  const boardId = (options.find(({ id }) => id === preferredBoardId) ?? options[0])?.id

  useEffect(() => {
    if (boardId === undefined) return

    const controller = new AbortController()
    const { signal } = controller
    getBoard(boardId, signal).then(
      (data) => {
        if (!signal.aborted) setBoardResult({ id: boardId, reload, refresh, data })
      },
      (failure: unknown) => {
        if (signal.aborted) return
        setBoardResult((previous) => ({
          id: boardId,
          reload,
          refresh,
          data: previous?.id === boardId ? previous.data : undefined,
          error: errorMessage(failure),
        }))
      },
    )
    return () => controller.abort()
  }, [boardId, reload, refresh])

  const currentBoard = boardResult?.id === boardId ? boardResult : null
  const loadedBoard = currentBoard?.data
  const board = useMemo(() => {
    if (!loadedBoard || pendingMove?.boardId !== loadedBoard.id) return loadedBoard
    return { ...loadedBoard, cards: applyCardMove(loadedBoard.cards, pendingMove.move) }
  }, [loadedBoard, pendingMove])
  const loading = result?.reload !== reload || (boardId !== undefined && (
    currentBoard?.reload !== reload || currentBoard?.refresh !== refresh
  ))
  const readOnly = board?.read_only === true
  const locked = editLocked || readOnly
  const lockLabel = readOnly ? 'The server is read-only' : locked ? 'Unlock editing' : 'Lock editing'
  const invalidFiles = board?.invalid ?? []
  const hidden = boardId === undefined ? [] : hiddenByBoard.get(boardId) ?? storedHiddenColumns(boardId)
  const hiddenColumns = board?.columns.filter(({ id }) => hidden.includes(id)) ?? []
  const highlightedId = highlighted?.boardId === board?.id ? highlighted?.id : undefined
  const hasHighlightedCard = Boolean(highlightedId && board?.cards.some(({ id }) => highlightedId === id))

  useLayoutEffect(() => {
    const url = new URL(location.href)
    const id = url.searchParams.get('card')
    if (!id || history.state?.tasklodeCard === id) return
    // Let Back close a card opened from a shared link, too.
    history.replaceState(history.state, '', withUrlParam(url.href, 'card', null))
    history.pushState({ tasklodeCard: id }, '', url)
  }, [])

  useEffect(() => {
    function syncUrl() {
      closingCard.current = false
      const params = new URLSearchParams(location.search)
      setQuery(params.get('q') ?? '')
      setPreferredBoardId(params.get('board'))
      setCardId(params.get('card'))
    }

    function focusFilter(event: KeyboardEvent) {
      if (event.key !== '/' || event.defaultPrevented || event.ctrlKey || event.metaKey || event.altKey || event.isComposing) return
      const target = event.target
      if (target instanceof HTMLElement && (
        target.isContentEditable || target.closest('input, textarea, select, dialog[open], [role="menu"]')
      )) return

      event.preventDefault()
      filterRef.current?.focus()
    }

    window.addEventListener('keydown', focusFilter)
    window.addEventListener('popstate', syncUrl)
    return () => {
      window.removeEventListener('keydown', focusFilter)
      window.removeEventListener('popstate', syncUrl)
    }
  }, [])

  useLayoutEffect(() => {
    const previous = previouslyOpen.current
    previouslyOpen.current = cardId
    if (cardId || !previous) return

    const card = document.querySelector<HTMLElement>(`.columns [data-card-id="${CSS.escape(previous)}"]`)
    if (card) card.focus()
    else filterRef.current?.focus({ preventScroll: true })
  }, [cardId])

  useEffect(() => {
    if (!hasHighlightedCard) return

    const timeout = window.setTimeout(() => setHighlighted(null), 1600)
    return () => window.clearTimeout(timeout)
  }, [hasHighlightedCard, highlighted])

  useEffect(() => {
    if (!moveError) return

    const timeout = window.setTimeout(() => setMoveError(null), 4200)
    return () => window.clearTimeout(timeout)
  }, [moveError])

  function toggleEditLock() {
    const next = !editLocked
    setEditLocked(next)
    try {
      localStorage.setItem(lockStorageKey, String(next))
    } catch {
      // The preference still applies for this page.
    }
  }

  async function saveMove(move: CardMove) {
    if (!boardId || locked || loading || pendingMoveRef.current) return
    pendingMoveRef.current = true
    setMoveError(null)
    setPendingMove({ boardId, move })

    try {
      await moveCard(boardId, move)
      setBoardResult((previous) => {
        if (previous?.id !== boardId || !previous.data) return previous
        const data = previous.data
        return { ...previous, data: { ...data, cards: applyCardMove(data.cards, move) } }
      })
      setRefresh((count) => count + 1)
    } catch (failure) {
      setMoveError({ boardId, message: errorMessage(failure) })
    } finally {
      pendingMoveRef.current = false
      setPendingMove(null)
    }
  }

  function updateQuery(value: string) {
    setQuery(value)
    history.replaceState(history.state, '', withUrlParam(location.href, 'q', value))
  }

  function openCard(id: string) {
    if (new URLSearchParams(location.search).has('card')) return
    history.pushState({ tasklodeCard: id }, '', withUrlParam(location.href, 'card', id))
    setCardId(id)
  }

  function closeCard() {
    if (closingCard.current) return
    if (history.state?.tasklodeCard === cardId) {
      closingCard.current = true
      history.back()
    } else {
      history.replaceState(history.state, '', withUrlParam(location.href, 'card', null))
      setCardId(null)
    }
  }

  function updateHidden(columnId: string, hide: boolean) {
    if (boardId === undefined) return

    const next = hide ? [...hidden, columnId] : hidden.filter((id) => id !== columnId)
    setHiddenByBoard((previous) => new Map(previous).set(boardId, next))
    try {
      localStorage.setItem(hiddenStorageKey(boardId), JSON.stringify(next))
    } catch {
      // The preference still applies for this page.
    }
    if (hide || hiddenColumns.length === 1) filterRef.current?.focus({ preventScroll: true })
  }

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
                const id = event.target.value
                history.replaceState(history.state, '', withUrlParam(location.href, 'board', id === options[0]?.id ? null : id))
                setPreferredBoardId(id)
                setBoardResult(null)
                setShowProblems(false)
              }}
            >
              {options.map(({ id }) => <option key={id} value={id}>{id}</option>)}
            </ToolbarSelect>
          )}
          <ThemeControls />
          <ReloadButton
            loading={loading}
            onClick={() => {
              setReload((count) => count + 1)
              setShowProblems(false)
            }}
          />
          <button
            className="icon-button lock-button"
            type="button"
            aria-label="Lock editing"
            aria-pressed={locked}
            title={lockLabel}
            disabled={readOnly}
            onClick={toggleEditLock}
          >
            <LockIcon locked={locked} />
          </button>
          {locked && <span className="lock-indicator">{readOnly ? 'Read-only' : 'Locked'}</span>}
          {hiddenColumns.length > 0 && (
            <ActionMenu
              label={`${hiddenColumns.length} hidden`}
              className="hidden-columns-toggle"
              groups={[{
                label: 'Show column',
                actions: hiddenColumns.map(({ id, name }) => ({
                  id,
                  label: name,
                  run: () => updateHidden(id, false),
                })),
              }]}
            >
              {hiddenColumns.length} hidden
            </ActionMenu>
          )}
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
            <ul aria-labelledby={problemsHeadingId}>
              {invalidFiles.map(({ path, error }, index) => (
                <li key={`${path}-${index}`}>
                  <code>{path}</code> · <span>{error}</span>
                </li>
              ))}
            </ul>
          </section>
        )}
      </header>

      <label className="filter-bar">
        <SearchIcon />
        <input
          ref={filterRef}
          type="search"
          aria-label="Filter by keyword or by field"
          aria-keyshortcuts="/"
          placeholder="Filter by keyword or by field"
          spellCheck={false}
          value={query}
          onChange={(event) => updateQuery(event.target.value)}
          onKeyDown={(event) => {
            if (event.key !== 'Escape') return
            event.preventDefault()
            updateQuery('')
          }}
        />
      </label>

      {boards === null && <p className="notice" role="status">Loading boards…</p>}
      {boards && 'error' in boards && (
        <p className="notice error" role="alert">Could not load boards. {boards.error}</p>
      )}
      {boards && 'data' in boards && boardId === undefined && <p className="notice">No boards found.</p>}
      {boardId !== undefined && !currentBoard && <p className="notice" role="status">Loading board…</p>}
      {currentBoard?.error && (
        <p className="notice error" role="alert">Could not load board. {currentBoard.error}</p>
      )}
      {board && (
        <BoardView
          key={board.id}
          board={board}
          locked={locked}
          dragDisabled={loading || pendingMove !== null}
          query={query}
          hidden={hidden}
          highlightedId={highlightedId}
          onSaved={(createdId) => {
            if (createdId) setHighlighted({ boardId: board.id, id: createdId })
            setRefresh((count) => count + 1)
          }}
          onHide={(id) => updateHidden(id, true)}
          onMove={saveMove}
          onOpenCard={openCard}
          removalFocus={() => filterRef.current}
        />
      )}
      {board && cardId && (
        <CardPanel
          key={JSON.stringify([board.id, cardId])}
          board={board}
          id={cardId}
          locked={locked}
          onClose={closeCard}
          onSaved={() => setRefresh((count) => count + 1)}
        />
      )}
      {moveError && moveError.boardId === boardId && <p className="move-toast" role="alert">{moveError.message}</p>}
    </main>
  )
}
