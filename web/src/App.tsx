import { useEffect, useId, useLayoutEffect, useMemo, useRef, useState } from 'react'
import type { SelectHTMLAttributes } from 'react'
import { getBoard, getBoards, getChanges, moveCard, RequestError, writeActivity } from './api.ts'
import type { Board, BoardSummary, CardMove } from './api.ts'
import ActionMenu from './ActionMenu.tsx'
import ArchiveDialog from './ArchiveDialog.tsx'
import BoardView from './BoardView.tsx'
import CardPanel from './CardPanel.tsx'
import PeopleManager from './PeopleManager.tsx'
import AreaManager from './AreaManager.tsx'
import GitPanel from './GitPanel.tsx'
import { withUrlParam } from './cardPanel.ts'
import { applyCardMove } from './cardMove.ts'
import { AlertIcon, ChevronDownIcon, LockIcon, SearchIcon } from './icons.tsx'
import { deferReload, retryDelay } from './liveReload.ts'
import { parseTableSort } from './tableSort.ts'
import type { TableSort } from './tableSort.ts'
import TableView from './TableView.tsx'
import StatusMark from './StatusMark.tsx'
import ViewOptions from './ViewOptions.tsx'
import ViewTabs from './ViewTabs.tsx'
import type { View } from './ViewTabs.tsx'
import { t } from './i18n/index.ts'

type Snapshot = {
  options: BoardSummary[]
  board?: Board
  fingerprint?: string
  error?: string
}

const lockStorageKey = 'tasklode-edit-locked'

function errorMessage(error: unknown): string {
  return error instanceof Error ? error.message : t('app.unexpectedError')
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

function viewFromUrl(params: URLSearchParams): View | null {
  const view = params.get('view')
  return view === 'board' || view === 'table' ? view : null
}

function viewStorageKey(boardId: string): string {
  return `tasklode-view:${boardId}`
}

function storedView(boardId: string | undefined): View {
  try {
    if (boardId !== undefined && localStorage.getItem(viewStorageKey(boardId)) === 'table') return 'table'
  } catch {
    // The preference is optional when storage is disabled.
  }
  return 'board'
}

function storedEditLock(): boolean {
  try {
    return localStorage.getItem(lockStorageKey) === 'true'
  } catch {
    return false
  }
}

function pause(ms: number, signal: AbortSignal): Promise<void> {
  if (signal.aborted) return Promise.resolve()
  return new Promise((resolve) => {
    function finish() {
      window.clearTimeout(timer)
      signal.removeEventListener('abort', finish)
      resolve()
    }
    const timer = window.setTimeout(finish, ms)
    signal.addEventListener('abort', finish, { once: true })
  })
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
        aria-label={t('theme.label')}
        value={theme}
        onChange={(event) => {
          setTheme(event.target.value)
          applyPreference('theme', event.target.value)
        }}
      >
        <option value="tasklode">Tasklode</option>
        <option value="github">{t('theme.github')}</option>
      </ToolbarSelect>
      <ToolbarSelect
        aria-label={t('theme.colorMode')}
        value={mode}
        onChange={(event) => {
          setMode(event.target.value)
          applyPreference('mode', event.target.value)
        }}
      >
        <option value="system">{t('theme.system')}</option>
        <option value="dark">{t('theme.dark')}</option>
        <option value="light">{t('theme.light')}</option>
      </ToolbarSelect>
    </>
  )
}

function readHiddenFields(key: string): string[] {
  try {
    const saved: unknown = JSON.parse(localStorage.getItem(key) ?? '[]')
    return Array.isArray(saved) ? saved.filter((field): field is string => typeof field === 'string') : []
  } catch {
    return []
  }
}

export default function App() {
  const [snapshot, setSnapshot] = useState<Snapshot | null>(null)
  const [preferredBoardId, setPreferredBoardId] = useState(() => new URLSearchParams(location.search).get('board'))
  const [offline, setOffline] = useState(false)
  const [gitRefresh, setGitRefresh] = useState(0)
  const dragging = useRef(false)
  const [peopleTrigger, setPeopleTrigger] = useState<HTMLButtonElement>()
  const [areaTrigger, setAreaTrigger] = useState<HTMLButtonElement>()
  const [editLocked, setEditLocked] = useState(storedEditLock)
  const [pendingMove, setPendingMove] = useState<{ boardId: string; move: CardMove } | null>(null)
  const pendingMoveRef = useRef(false)
  const [moveError, setMoveError] = useState<{ boardId: string; message: string } | null>(null)
  const [query, setQuery] = useState(queryFromUrl)
  const [cardId, setCardId] = useState(() => new URLSearchParams(location.search).get('card'))
  const [viewParam, setViewParam] = useState(() => viewFromUrl(new URLSearchParams(location.search)))
  const [hiddenFieldsByView, setHiddenFieldsByView] = useState(new Map<string, string[]>())
  const [sort, setSort] = useState(() => parseTableSort(new URLSearchParams(location.search).get('sort')))
  const previouslyOpen = useRef<string | null>(null)
  const closingCard = useRef(false)
  const [hiddenByBoard, setHiddenByBoard] = useState(() => new Map<string, string[]>())
  const [highlighted, setHighlighted] = useState<{ boardId: string; id: string } | null>(null)
  const filterRef = useRef<HTMLInputElement>(null)
  const viewsId = useId()
  const problemsId = useId()
  const problemsHeadingId = useId()

  useEffect(() => {
    let active: AbortController | undefined
    let fingerprint: string | undefined

    async function poll(signal: AbortSignal) {
      let failures = 0
      let first = true
      const busy = (revision?: number) => {
        const writes = writeActivity()
        return deferReload(dragging.current, writes.pending, revision !== undefined && writes.revision !== revision)
      }
      while (!signal.aborted) {
        try {
          const { fingerprint: latest } = await getChanges(first || failures > 0 ? undefined : fingerprint, signal)
          first = false
          if (signal.aborted) return
          if (latest !== fingerprint) {
            while (busy() && !signal.aborted) await pause(100, signal)
            if (signal.aborted) return

            const { revision } = writeActivity()
            let next: Snapshot | { error: string }
            try {
              const options = await getBoards(signal)
              const id = (options.find(({ id }) => id === preferredBoardId) ?? options[0])?.id
              const board = id === undefined ? undefined : await getBoard(id, signal)
              next = { options, board, fingerprint: latest }
            } catch (error) {
              if (!(error instanceof RequestError)) throw error
              next = { error: error.message }
            }
            if (signal.aborted) return
            if (busy(revision)) continue
            // Keep the last board on screen if config.yml is briefly invalid.
            setSnapshot((previous) => 'options' in next ? next : { options: [], ...previous, ...next })
            fingerprint = latest
          }
          setGitRefresh((value) => value + 1)
          failures = 0
          setOffline(false)
        } catch {
          if (signal.aborted) return
          setOffline(true)
          await pause(retryDelay(failures++), signal)
        }
      }
    }

    function visibilityChanged() {
      if (document.visibilityState === 'visible') {
        if (active) return
        active = new AbortController()
        void poll(active.signal)
      } else {
        active?.abort()
        active = undefined
      }
    }

    document.addEventListener('visibilitychange', visibilityChanged)
    visibilityChanged()
    return () => {
      active?.abort()
      document.removeEventListener('visibilitychange', visibilityChanged)
    }
  }, [preferredBoardId])

  const options = snapshot?.options ?? []
  const boardId = (options.find(({ id }) => id === preferredBoardId) ?? options[0])?.id
  const view = viewParam ?? storedView(boardId)
  const loadedBoard = snapshot?.board?.id === boardId ? snapshot?.board : undefined
  const board = useMemo(() => {
    if (!loadedBoard || pendingMove?.boardId !== loadedBoard.id) return loadedBoard
    return { ...loadedBoard, cards: applyCardMove(loadedBoard.cards, pendingMove.move) }
  }, [loadedBoard, pendingMove])
  const readOnly = board?.read_only === true
  const locked = editLocked || readOnly
  const lockLabel = readOnly ? t('lock.serverReadOnly') : locked ? t('lock.unlock') : t('lock.lock')
  const invalidFiles = board?.invalid ?? []
  const hidden = boardId === undefined ? [] : hiddenByBoard.get(boardId) ?? storedHiddenColumns(boardId)
  const hiddenColumns = board?.columns.filter(({ id }) => hidden.includes(id)) ?? []
  const hiddenCount = hiddenColumns.length
  const hiddenLabel = t(hiddenCount === 1 ? 'board.hidden.one' : 'board.hidden.other', { count: hiddenCount })
  const highlightedId = highlighted?.boardId === board?.id ? highlighted?.id : undefined
  const hasHighlightedCard = Boolean(highlightedId && board?.cards.some(({ id }) => highlightedId === id))

  useLayoutEffect(() => {
    dragging.current = false
  }, [boardId, view])

  useLayoutEffect(() => {
    const url = new URL(location.href)
    const id = url.searchParams.get('card')
    if (!id || history.state?.tasklodeCard === id) return
    // Let Back close a card opened from a shared link, too.
    history.replaceState(history.state, '', withUrlParam(url.href, 'card', null))
    history.pushState({ tasklodeCard: id }, '', url)
  }, [])

  useLayoutEffect(() => {
    if (boardId !== undefined && view === 'table' && viewParam === null) {
      history.replaceState(history.state, '', withUrlParam(location.href, 'view', view))
    }
  }, [boardId, view, viewParam])

  useEffect(() => {
    function syncUrl() {
      closingCard.current = false
      const params = new URLSearchParams(location.search)
      setQuery(params.get('q') ?? '')
      setPreferredBoardId(params.get('board'))
      setCardId(params.get('card'))
      setViewParam(viewFromUrl(params))
      setSort(parseTableSort(params.get('sort')))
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

    const card = document.querySelector<HTMLElement>(`.view-panel:not([hidden]) [data-card-id="${CSS.escape(previous)}"]`)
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
    if (!boardId || locked || pendingMoveRef.current) return
    pendingMoveRef.current = true
    setMoveError(null)
    setPendingMove({ boardId, move })

    try {
      await moveCard(boardId, move)
      setSnapshot((previous) => {
        if (previous?.board?.id !== boardId) return previous
        const board = previous.board
        return { ...previous, board: { ...board, cards: applyCardMove(board.cards, move) } }
      })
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

  function updateView(next: View) {
    if (boardId === undefined) return
    setViewParam(next)
    history.replaceState(history.state, '', withUrlParam(location.href, 'view', next === 'table' ? next : null))
    try {
      localStorage.setItem(viewStorageKey(boardId), next)
    } catch {
      // The preference still applies for this page.
    }
  }

  const viewFieldsKey = `tasklode-view-fields:${view}:${boardId}`
  const hiddenFields = hiddenFieldsByView.get(viewFieldsKey) ?? readHiddenFields(viewFieldsKey)

  function toggleField(field: string) {
    const next = hiddenFields.includes(field) ? hiddenFields.filter((item) => item !== field) : [...hiddenFields, field]
    setHiddenFieldsByView((previous) => new Map(previous).set(viewFieldsKey, next))
    try {
      localStorage.setItem(viewFieldsKey, JSON.stringify(next))
    } catch {
      // The preference still applies for this page.
    }
  }

  function updateSort(next: TableSort) {
    setSort(next)
    history.replaceState(history.state, '', withUrlParam(location.href, 'sort', next))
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
              aria-label={t('view.board')}
              value={boardId}
              onChange={(event) => {
                const id = event.target.value
                const url = withUrlParam(location.href, 'board', id === options[0]?.id ? null : id)
                url.searchParams.delete('view')
                history.replaceState(history.state, '', url)
                setPreferredBoardId(id)
                setViewParam(null)
              }}
            >
              {options.map(({ id }) => <option key={id} value={id}>{id}</option>)}
            </ToolbarSelect>
          )}
          <ThemeControls />
          <GitPanel refresh={gitRefresh} locked={locked || !board} offline={offline} />
          <button
            className="icon-button lock-button"
            type="button"
            aria-label={t('lock.lock')}
            aria-pressed={locked}
            title={lockLabel}
            disabled={readOnly}
            onClick={toggleEditLock}
          >
            <LockIcon locked={locked} />
          </button>
          <button type="button" aria-haspopup="dialog" disabled={!board || locked || offline}
            onClick={(event) => setAreaTrigger(event.currentTarget)}>
            {t('area.manage')}
          </button>
          {areaTrigger && board && !locked && (
            <AreaManager trigger={areaTrigger} areas={board.areas ?? []}
              onClose={() => setAreaTrigger(undefined)}
              onSaved={(areas, change) => setSnapshot((previous) => {
                if (!previous?.board) return previous
                const { board } = previous
                const cards = change
                  ? board.cards.map((card) => card.area === change.name ? { ...card, area: change.replacement } : card)
                  : board.cards
                return { ...previous, board: { ...board, areas, cards } }
              })} />
          )}
          <button type="button" aria-haspopup="dialog" disabled={!board || locked || offline}
            onClick={(event) => setPeopleTrigger(event.currentTarget)}>
            {t('people.manage')}
          </button>
          {peopleTrigger && board && !locked && (
            <PeopleManager trigger={peopleTrigger} onClose={() => setPeopleTrigger(undefined)} />
          )}
          {locked && <span className="toolbar-status">{readOnly ? t('lock.readOnly') : t('lock.locked')}</span>}
          {offline && <span className="toolbar-status" role="status">{t('app.offline')}</span>}
          {hiddenColumns.length > 0 && (
            <ActionMenu
              label={hiddenLabel}
              className="hidden-columns-toggle"
              groups={[{
                label: t('column.menu.show'),
                actions: hiddenColumns.map(({ id, name, color }) => ({
                  id,
                  label: name,
                  content: <StatusMark name={name} color={color} />,
                  run: () => updateHidden(id, false),
                })),
              }]}
            >
              {hiddenLabel}
            </ActionMenu>
          )}
          {invalidFiles.length > 0 && (
            <button
              className="problems-toggle"
              type="button"
              aria-label={t(invalidFiles.length === 1 ? 'board.invalidCount.one' : 'board.invalidCount.other', { count: invalidFiles.length })}
              popoverTarget={problemsId}
              title={t('board.invalidFiles')}
            >
              <AlertIcon />
              {invalidFiles.length}
            </button>
          )}
        </div>
        {invalidFiles.length > 0 && (
          <section className="problems" id={problemsId} aria-labelledby={problemsHeadingId} popover="auto">
            <h2 id={problemsHeadingId}>{t('board.invalidFilesHelp')}</h2>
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

      {boardId !== undefined && (
        <div className="view-bar">
          <ViewTabs id={viewsId} view={view} onChange={updateView} />
          {board && (
            <ArchiveDialog
              key={board.id}
              board={board}
              fingerprint={snapshot?.fingerprint}
              locked={locked}
              focusFilter={() => filterRef.current?.focus({ preventScroll: true })}
              onRestored={(id) => setHighlighted({ boardId: board.id, id })}
            />
          )}
        </div>
      )}

      <div className="filter-tools">
        <label className="filter-bar">
          <SearchIcon />
          <input
            ref={filterRef}
            type="search"
            aria-label={t('filter.label')}
            aria-keyshortcuts="/"
            placeholder={t('filter.label')}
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
        {board && <ViewOptions view={view} hiddenFields={hiddenFields} sort={sort} onToggle={toggleField} onSortChange={updateSort} />}
      </div>

      {!snapshot && !offline && <p className="notice" role="status">{t('board.loadingList')}</p>}
      {snapshot && !snapshot.error && boardId === undefined && <p className="notice">{t('board.empty')}</p>}
      {boardId !== undefined && !board && !snapshot?.error && !offline && <p className="notice" role="status">{t('board.loading')}</p>}
      {snapshot?.error && (
        <p className="notice error" role="alert">{t('board.loadError', { error: snapshot.error })}</p>
      )}
      {boardId !== undefined && (
        <>
          <div className="view-panel" id={`${viewsId}-board-panel`} role="tabpanel"
            aria-labelledby={`${viewsId}-board-tab`} hidden={view !== 'board'}>
            {board && view === 'board' && (
              <BoardView
                key={board.id}
                board={board}
                locked={locked}
                dragDisabled={pendingMove !== null}
                onDragChange={(active) => { dragging.current = active }}
                query={query}
                hidden={hidden}
                hiddenFields={hiddenFields}
                highlightedId={highlightedId}
                onSaved={(createdId) => {
                  if (createdId) setHighlighted({ boardId: board.id, id: createdId })
                }}
                onHide={(id) => updateHidden(id, true)}
                onMove={saveMove}
                onOpenCard={openCard}
                removalFocus={() => filterRef.current}
              />
            )}
          </div>
          <div className="view-panel" id={`${viewsId}-table-panel`} role="tabpanel"
            aria-labelledby={`${viewsId}-table-tab`} hidden={view !== 'table'}>
            {board && view === 'table' && (
              <TableView
                key={board.id}
                board={board}
                query={query}
                sort={sort}
                hiddenFields={hiddenFields}
                highlightedId={highlightedId}
                onSortChange={updateSort}
                onClearFilter={() => {
                  updateQuery('')
                  filterRef.current?.focus()
                }}
                onOpenCard={openCard}
              />
            )}
          </div>
        </>
      )}
      {board && cardId && (
        <CardPanel
          key={JSON.stringify([board.id, cardId])}
          board={board}
          id={cardId}
          locked={locked}
          offline={offline}
          fingerprint={snapshot?.fingerprint}
          onClose={closeCard}
        />
      )}
      {moveError && moveError.boardId === boardId && <p className="move-toast" role="alert">{moveError.message}</p>}
    </main>
  )
}
