import { useEffect, useId, useLayoutEffect, useMemo, useRef, useState } from 'react'
import { getBoard, getBoards, getChanges, moveCard, RequestError, takeLocalCardChanges, taskActor, writeActivity } from './api.ts'
import type { Board, BoardList, BoardSummary, CardMove, LinkTask, Preferences, Renumbered, RepositoryOption } from './api.ts'
import ActionMenu from './ActionMenu.tsx'
import ArchiveDialog from './ArchiveDialog.tsx'
import BoardView from './BoardView.tsx'
import { defaultBoardColumnWidth, fitBoardColumnWidth, maxColumnWidth, minBoardColumnWidth } from './columnWidths.ts'
import CardPanel from './CardPanel.tsx'
import PeopleManager from './PeopleManager.tsx'
import BoardSettings, { ProjectNameSettings } from './BoardSettings.tsx'
import BoardManager from './BoardManager.tsx'
import GitPanel, { GitQuickCommit } from './GitPanel.tsx'
import { PriorityColors } from './priorityColors.ts'
import { localList, readLocal, renameLocalBoard, saveLocal, usePreferences } from './preferences.ts'
import { SettingsNavigation, settingsFromUrl } from './settingsNavigation.ts'
import type { SettingsSection } from './settingsNavigation.ts'
import SettingsWindow, { AboutSettings, AppearanceSettings, ProfileSettings } from './SettingsWindow.tsx'
import { cardUrl, withUrlParam } from './cardPanel.ts'
import { applyCardMove } from './cardMove.ts'
import { selectBoard } from './boardSelection.ts'
import { updateRepositoryLabel } from './repositorySelection.ts'
import { parseBoardSort } from './boardSort.ts'
import { AlertIcon, ChevronDownIcon, LockIcon, SearchIcon, SettingsIcon } from './icons.tsx'
import { deferReload, detectCardActivity, retryDelay } from './liveReload.ts'
import type { CardActivity } from './liveReload.ts'
import { parseTableSort, resolveTableSort } from './tableSort.ts'
import type { TableSort } from './tableSort.ts'
import TableView from './TableView.tsx'
import StatusMark from './StatusMark.tsx'
import ViewOptions from './ViewOptions.tsx'
import ViewTabs from './ViewTabs.tsx'
import type { View } from './ViewTabs.tsx'
import { resolveCardFields, resolveTableColumns, visibleTableColumns } from './viewFields.ts'
import { t } from './i18n/index.ts'

type Snapshot = {
  project?: Omit<BoardList, 'boards'>
  options: BoardSummary[]
  board?: Board
  activity?: ReadonlyMap<string, CardActivity>
  fingerprint?: string
  error?: string
}

function errorMessage(error: unknown): string {
  return error instanceof Error ? error.message : t('app.unexpectedError')
}

function hiddenStorageKey(boardId: string): string {
  return `tasklode-hidden-columns:${boardId}`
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

function tableSortStorageKey(boardId: string): string {
  return `tasklode-table-sort:${boardId}`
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

export default function App({ repositories: initialRepositories, repository }: { repositories?: RepositoryOption[]; repository?: string }) {
  const [snapshot, setSnapshot] = useState<Snapshot | null>(null)
  const [preferredBoardId, setPreferredBoardId] = useState(() => new URLSearchParams(location.search).get('board'))
  const [offline, setOffline] = useState(false)
  const [gitRefresh, setGitRefresh] = useState(0)
  const dragging = useRef(false)
  const [boardRevision, setBoardRevision] = useState(0)
  const [settings, setSettings] = useState(() => settingsFromUrl(new URLSearchParams(location.search)))
  const [settingsClosing, setSettingsClosing] = useState(false)
  const settingsTrigger = useRef<HTMLElement | null>(null)
  const gearRef = useRef<HTMLButtonElement>(null)
  const [pendingMove, setPendingMove] = useState<{ boardId: string; move: CardMove } | null>(null)
  const pendingMoveRef = useRef(false)
  const [moveError, setMoveError] = useState<{ boardId: string; message: string } | null>(null)
  const [renumbered, setRenumbered] = useState<Renumbered[]>([])
  const lastRenumbered = useRef('')
  const [query, setQuery] = useState(queryFromUrl)
  const [cardId, setCardId] = useState(() => new URLSearchParams(location.search).get('card'))
  const [viewParam, setViewParam] = useState(() => viewFromUrl(new URLSearchParams(location.search)))
  const [sortOverride, setSortOverride] = useState<TableSort | undefined>(
    () => parseTableSort(new URLSearchParams(location.search).get('sort')) ?? undefined,
  )
  const previouslyOpen = useRef<string | null>(null)
  const closingCard = useRef(false)
  const [highlighted, setHighlighted] = useState<{ boardId: string; id: string } | null>(null)
  const [linkedTarget, setLinkedTarget] = useState<LinkTask>()
  const filterRef = useRef<HTMLInputElement>(null)
  const filterHelpId = useId()
  const filterHelpHeadingId = useId()
  const viewsId = useId()
  const problemsId = useId()
  const problemsHeadingId = useId()

  const serverReadOnly = snapshot?.project?.read_only === true
  const profile = usePreferences(gitRefresh, snapshot?.fingerprint, serverReadOnly)
  const personal = Boolean(profile.identity?.user)
  const { prefs } = profile
  const showAvatars = profile.ready && prefs.show_avatars === true
  const membersForAvatars = useMemo(() => showAvatars && snapshot?.board
    ? new Map(snapshot.board.users.map((member) => [member.id, member]))
    : undefined, [showAvatars, snapshot?.board])
  const shortcutsEnabled = prefs.shortcuts_enabled !== false
  const canSelectBoard = preferredBoardId !== null || profile.ready || Boolean(profile.error)
  const homeBoard = preferredBoardId === null && profile.ready ? prefs.home_board : undefined

  useEffect(() => {
    if (!canSelectBoard) return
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
          const { fingerprint: latest, renumbered: repairs = [] } = await getChanges(first || failures > 0 ? undefined : fingerprint, signal)
          first = false
          if (signal.aborted) return
          const notice = repairs.length ? JSON.stringify(repairs) : ''
          if (notice !== lastRenumbered.current) {
            lastRenumbered.current = notice
            if (repairs.length) setRenumbered(repairs)
          }
          if (latest !== fingerprint) {
            while (busy() && !signal.aborted) await pause(100, signal)
            if (signal.aborted) return

            const { revision } = writeActivity()
            let next: Snapshot | { error: string }
            try {
              const { boards: options, ...project } = await getBoards(signal)
              const chosen = selectBoard(options, preferredBoardId, homeBoard)
              const board = chosen && { ...await getBoard(chosen.id, signal), path: chosen.path }
              next = { options, board, project, fingerprint: latest }
            } catch (error) {
              if (!(error instanceof RequestError)) throw error
              next = { error: error.message }
            }
            if (signal.aborted) return
            if (busy(revision)) continue
            if ('options' in next) {
              const localChanges = takeLocalCardChanges()
              const at = performance.now()
              const currentUser = taskActor()
              setSnapshot((previous) => ({
                ...next,
                activity: detectCardActivity(previous?.board, next.board, previous?.activity, at, currentUser, localChanges),
              }))
            } else {
              // Keep the last board on screen if config.yml is briefly invalid.
              setSnapshot((previous) => ({ options: [], ...previous, ...next }))
            }
            fingerprint = latest
          }
          setGitRefresh((value) => value + 1)
          failures = 0
          setOffline(false)
        } catch (error) {
          if (signal.aborted) return
          if (error instanceof RequestError && error.status === 410) {
            setSnapshot({ options: [], error: `${error.message}. ${t('app.removeRepositoryHint')}` })
            fingerprint = undefined
          }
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
  }, [canSelectBoard, preferredBoardId, homeBoard, boardRevision])

  const projectName = snapshot?.project?.project_name
  const repositories = useMemo(() => initialRepositories && updateRepositoryLabel(initialRepositories, repository, projectName),
    [initialRepositories, repository, projectName])
  useEffect(() => {
    document.title = projectName ? t('app.projectTitle', { project: projectName }) : 'Tasklode'
  }, [projectName])

  const options = snapshot?.options ?? []
  const chosenBoard = canSelectBoard ? selectBoard(options, preferredBoardId, homeBoard) : undefined
  const boardId = chosenBoard?.id
  const boardContentKey = JSON.stringify([boardId, chosenBoard?.path])
  const loadedBoard = snapshot?.board?.id === boardId ? snapshot?.board : undefined
  const board = useMemo(() => {
    if (!loadedBoard || pendingMove?.boardId !== loadedBoard.id) return loadedBoard
    return { ...loadedBoard, cards: applyCardMove(loadedBoard.cards, pendingMove.move) }
  }, [loadedBoard, pendingMove])
  const savedView = boardId !== undefined && Object.hasOwn(prefs.default_view ?? {}, boardId)
    ? prefs.default_view?.[boardId] : undefined
  const defaultView = savedView ?? (boardId !== undefined && !personal && readLocal(viewStorageKey(boardId)) === 'table'
    ? 'table' : 'board')
  const view = viewParam ?? defaultView ?? 'board'
  const localSort = boardId !== undefined && profile.identity?.user === null
    ? parseTableSort(readLocal(tableSortStorageKey(boardId))) : null
  const { sort, saved: savedSort } = resolveTableSort(
    sortOverride, boardId, profile.ready ? prefs.table_sort : undefined, localSort,
  )
  const editLocked = prefs.edit_locked === true
  const readOnly = serverReadOnly || board?.read_only === true
  const locked = editLocked || readOnly || (profile.identity === null && !profile.error)
  const refreshGit = () => setGitRefresh((value) => value + 1)
  const readOnlyLabel = t(serverReadOnly ? 'lock.serverReadOnly' : 'lock.readOnly')
  const lockLabel = readOnly ? readOnlyLabel : locked ? t('lock.unlock') : t('lock.lock')
  const invalidFiles = board?.invalid ?? []
  const diagnostics = [...invalidFiles, ...(board?.link_problems ?? [])]
  const revealed = linkedTarget?.board === boardId && !linkedTarget?.archived ? linkedTarget : undefined
  const revealedStatus = revealed && board?.cards.find(({ id }) => id === revealed.id)?.status
  const hidden = boardId === undefined ? [] : Object.hasOwn(prefs.hidden_columns ?? {}, boardId)
    ? prefs.hidden_columns?.[boardId] ?? []
    : personal ? [] : localList(hiddenStorageKey(boardId))
  const hiddenColumns = board?.columns.filter(({ id }) => hidden.includes(id)) ?? []
  const hiddenCount = hiddenColumns.length
  const hiddenLabel = t(hiddenCount === 1 ? 'board.hidden.one' : 'board.hidden.other', { count: hiddenCount })
  const highlightedId = highlighted?.boardId === board?.id ? highlighted?.id : undefined
  // Keep the previous board on screen while the next one loads, so switching does not flash.
  const [shown, setShown] = useState<{ key: string; board: NonNullable<typeof board> }>()
  if (board && (shown?.board !== board || shown.key !== boardContentKey)) setShown({ key: boardContentKey, board })
  const visible = board ? { key: boardContentKey, board } : boardId !== undefined && !snapshot?.error ? shown : undefined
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
    if (boardId === undefined || (!profile.ready && sortOverride === undefined)) return
    const url = new URL(location.href)
    if (url.searchParams.get('sort') !== sort) {
      history.replaceState(history.state, '', withUrlParam(url.href, 'sort', sort))
    }
  }, [boardId, profile.ready, sort, sortOverride])

  useEffect(() => {
    if (!board || !profile.ready || sortOverride === undefined) return
    if (sortOverride !== savedSort) {
      profile.change({ table_sort: { [board.id]: sortOverride } })
      if (!personal) saveLocal(tableSortStorageKey(board.id), sortOverride)
    }
    // The preference now owns the sort. Consume the URL or click override once.
    // eslint-disable-next-line react/set-state-in-effect
    setSortOverride(undefined)
  }, [board, personal, profile, savedSort, sortOverride])

  useEffect(() => {
    function syncUrl() {
      closingCard.current = false
      setLinkedTarget(undefined)
      const params = new URLSearchParams(location.search)
      setQuery(params.get('q') ?? '')
      setPreferredBoardId(params.get('board'))
      setCardId(params.get('card'))
      setViewParam(viewFromUrl(params))
      setSortOverride(parseTableSort(params.get('sort')) ?? undefined)
      const section = settingsFromUrl(params)
      setSettingsClosing(section === null)
      if (section) setSettings(section)
    }

    window.addEventListener('popstate', syncUrl)
    return () => window.removeEventListener('popstate', syncUrl)
  }, [])

  useEffect(() => {
    if (!shortcutsEnabled) return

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
    return () => window.removeEventListener('keydown', focusFilter)
  }, [shortcutsEnabled])

  useLayoutEffect(() => {
    const previous = previouslyOpen.current
    previouslyOpen.current = cardId
    if (cardId || !previous) return

    const card = document.querySelector<HTMLElement>(`.view-panel:not([hidden]) [data-card-id="${CSS.escape(previous)}"]`)
    if (card) card.focus()
    else filterRef.current?.focus({ preventScroll: true })
  }, [cardId])

  const revealedBoardId = board?.id
  useLayoutEffect(() => {
    if (!revealed || !revealedBoardId) return
    const card = document.querySelector<HTMLElement>(`.columns [data-card-id="${CSS.escape(revealed.id)}"]`)
    card?.scrollIntoView({ block: 'nearest', inline: 'nearest', behavior: 'instant' })
    card?.focus({ preventScroll: true })
  }, [revealed, revealedBoardId])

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

  useEffect(() => {
    if (!renumbered.length) return
    const timeout = window.setTimeout(() => setRenumbered([]), 4200)
    return () => window.clearTimeout(timeout)
  }, [renumbered])

  function toggleEditLock() {
    const next = !editLocked
    profile.change({ edit_locked: next })
    if (!personal) saveLocal('tasklode-edit-locked', String(next))
  }

  function showSettings(section: SettingsSection, trigger?: HTMLElement | null) {
    if (!settings) settingsTrigger.current = trigger ?? gearRef.current
    history.replaceState(history.state, '', withUrlParam(location.href, 'settings', section))
    setSettingsClosing(false)
    setSettings(section)
  }

  function closeSettings() {
    history.replaceState(history.state, '', withUrlParam(location.href, 'settings', null))
    setSettingsClosing(true)
  }

  function memberLink(id: string) {
    const url = withUrlParam(location.href, 'q', `assignee:${id}`)
    if (boardId !== undefined) url.searchParams.set('board', boardId)
    url.searchParams.delete('settings')
    url.searchParams.delete('card')
    return url.href
  }

  function filterMember(id: string) {
    updateQuery(`assignee:${id}`)
    if (!document.querySelector('dialog[open]:not(.settings-window)')) {
      settingsTrigger.current = filterRef.current
    }
    closeSettings()
  }

  function refreshBoard() {
    setBoardRevision((value) => value + 1)
  }

  function updateAppearance(patch: Preferences) {
    profile.change(patch)
    if (personal) return
    if (patch.theme) saveLocal('tasklode-theme', patch.theme)
    if (patch.style) saveLocal('tasklode-style', patch.style)
    if (patch.mode) saveLocal('tasklode-mode', patch.mode)
    if (patch.language) saveLocal('tasklode-language', patch.language)
    if (patch.reduce_motion !== undefined) saveLocal('tasklode-reduce-motion', String(patch.reduce_motion))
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
    setLinkedTarget(undefined)
    setQuery(value)
    history.replaceState(history.state, '', withUrlParam(location.href, 'q', value))
  }

  function updateView(next: View) {
    if (boardId === undefined) return
    setViewParam(next)
    history.replaceState(history.state, '', withUrlParam(location.href, 'view', next === 'table' ? next : null))
    profile.change({ default_view: { [boardId]: next } })
    if (!personal) saveLocal(viewStorageKey(boardId), next)
  }

  const viewFieldsKey = `tasklode-view-fields:${view}:${boardId}`
  const preferenceView = `${view}:${boardId}`
  const hiddenFields = prefs.hidden_fields?.[preferenceView] ?? (personal ? [] : localList(viewFieldsKey))
  const boardSort = board ? parseBoardSort(prefs.board_sort?.[board.id]) ?? 'manual' : 'manual'
  const columnSorts = board ? prefs.board_column_sort?.[board.id] : undefined
  const boardRef = useRef<HTMLDivElement>(null)
  const [fittedWidth, setFittedWidth] = useState(defaultBoardColumnWidth)
  const boardHidden = revealed ? hidden.filter((status) => status !== revealedStatus) : hidden
  // Size columns for the board on screen, which stays the previous one while the next loads.
  const shownBoard = visible?.board
  const visibleColumns = shownBoard?.columns.filter((column) => !boardHidden.includes(column.id)) ?? []
  const visibleColumnCount = visibleColumns.length
  const fitColumns = shownBoard !== undefined && prefs.board_fit_columns?.[shownBoard.id] === true
  const boardWidths = shownBoard && prefs.board_column_widths?.[shownBoard.id]
  const firstColumn = visibleColumns[0] ?? shownBoard?.columns[0]
  const firstColumnWidth = firstColumn && boardWidths && Object.hasOwn(boardWidths, firstColumn.id)
    ? boardWidths[firstColumn.id] : defaultBoardColumnWidth

  useLayoutEffect(() => {
    const container = boardRef.current
    if (!container || !fitColumns || view !== 'board') return

    function measure(element: HTMLDivElement) {
      const style = getComputedStyle(element)
      const gap = parseFloat(style.columnGap)
      // Leave room for the "Add column" button so fitted columns do not cause a scrollbar.
      const addColumn = element.querySelector<HTMLElement>('.add-column')
      const reserved = addColumn ? addColumn.offsetWidth + gap : 0
      const width = element.clientWidth - parseFloat(style.paddingLeft) - parseFloat(style.paddingRight) - reserved
      setFittedWidth(fitBoardColumnWidth(width, visibleColumnCount, gap, minBoardColumnWidth, maxColumnWidth))
    }

    measure(container)
    const observer = new ResizeObserver(() => measure(container))
    observer.observe(container)
    return () => observer.disconnect()
  }, [visible?.key, fitColumns, view, visibleColumnCount])

  function changeBoardWidths(width: number) {
    if (!board) return
    const columns = new Set([...Object.keys(boardWidths ?? {}), ...board.columns.map(({ id }) => id)])
    profile.change({
      board_fit_columns: { [board.id]: false },
      board_column_widths: { [board.id]: Object.fromEntries([...columns].map((id) => [id, width])) },
    })
  }

  function resizeBoardColumn(column?: string, width?: number) {
    if (!board) return
    const widths = fitColumns ? Object.fromEntries(visibleColumns.map(({ id }) => [id, fittedWidth])) : {}
    if (column !== undefined && width !== undefined) widths[column] = width
    profile.change({
      ...(fitColumns && { board_fit_columns: { [board.id]: false } }),
      board_column_widths: { [board.id]: widths },
    })
  }

  const cardFields = resolveCardFields(prefs.card_fields, hiddenFields)
  const tableOrder = resolveTableColumns(prefs.table_column_order)

  function toggleTableField(field: string) {
    const next = hiddenFields.includes(field) ? hiddenFields.filter((item) => item !== field) : [...hiddenFields, field]
    profile.change({ hidden_fields: { [preferenceView]: next } })
    if (!personal) saveLocal(viewFieldsKey, JSON.stringify(next))
  }

  function navigateToLink(target: LinkTask) {
    const url = withUrlParam(location.href, 'board', target.board)
    url.searchParams.delete('card')
    url.searchParams.set('view', 'board')
    history.replaceState(null, '', url)
    previouslyOpen.current = null
    setCardId(null)
    setPreferredBoardId(target.board)
    setViewParam('board')
    setLinkedTarget({ ...target })
    setHighlighted(target.archived ? null : { boardId: target.board, id: target.id })
  }

  function openCard(id: string) {
    if (boardId === undefined || new URLSearchParams(location.search).has('card')) return
    history.pushState({ tasklodeCard: id }, '', cardUrl(location.href, boardId, id))
    setPreferredBoardId(boardId)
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
    if (revealedStatus === columnId) setLinkedTarget(undefined)

    const next = hide ? [...hidden, columnId] : hidden.filter((id) => id !== columnId)
    profile.change({ hidden_columns: { [boardId]: next } })
    if (!personal) saveLocal(hiddenStorageKey(boardId), JSON.stringify(next))
    if (hide || hiddenColumns.length === 1) filterRef.current?.focus({ preventScroll: true })
  }

  const sharedDisabled = locked || offline || !board
  const preferencesDisabled = !profile.ready || (personal && (serverReadOnly || offline))
  return (
    <SettingsNavigation value={showSettings}>
    <PriorityColors value={board}>
    <main>
      {import.meta.env.MODE === 'demo' && <aside style={{
        display: 'flex', flex: 'none', flexWrap: 'wrap', alignItems: 'center', justifyContent: 'space-between',
        gap: '4px 12px', padding: '4px 12px', borderBlockEnd: '1px solid var(--border)',
      }}>
        <p>{t('demo.notice')}{' '}
          <a href="https://github.com/FTarkowski/tasklode#install">{t('demo.install')}</a>
          {' '}{t('demo.installSuffix')}
        </p>
        <button type="button" onClick={() => void import('./demo/backend.ts').then(({ resetDemo }) => resetDemo())}>
          {t('demo.reset')}
        </button>
      </aside>}
      <header className="toolbar">
        <div className="controls">
          <div className="project-header">
            <h1>Tasklode</h1>
            {repositories && repository ? <>
              <span className="project-separator" aria-hidden="true">/</span>
              <div className="board-picker repository-picker">
                <select
                  aria-label={t('app.switchRepository')}
                  title={projectName ?? repositories.find(({ slug }) => slug === repository)?.name}
                  value={repository}
                  onChange={(event) => {
                    const url = withUrlParam(new URL('/', location.href).href, 'repo', event.target.value)
                    location.assign(url)
                  }}
                >
                  {repositories.map(({ slug, name, warning }) => <option key={slug} value={slug} disabled={Boolean(warning)}>
                    {warning ? t('app.repositoryUnavailable', { name, warning }) : repositories.some((other) => other.slug !== slug && other.name === name)
                      ? t('app.repositoryOption', { name, slug }) : name}
                  </option>)}
                </select>
                <ChevronDownIcon />
              </div>
            </> : projectName && <>
              <span className="project-separator" aria-hidden="true">/</span>
              <span className="project-name" title={projectName}>{projectName}</span>
            </>}
            {boardId !== undefined && <>
              <span className="project-separator" aria-hidden="true">/</span>
              {options.length > 1 ? (
                <div className="board-picker">
                  <select
                    aria-label={t('board.switch')}
                    title={boardId}
                    value={boardId}
                    onChange={(event) => {
                      const id = event.target.value
                      const url = withUrlParam(location.href, 'board', id)
                      url.searchParams.delete('view')
                      url.searchParams.delete('sort')
                      // A new history entry lets Back return to the previous board.
                      history.pushState(null, '', url)
                      setLinkedTarget(undefined)
                      setPreferredBoardId(id)
                      setViewParam(null)
                      setSortOverride(undefined)
                    }}
                  >
                    {options.map(({ id, open_count }) => <option key={id} value={id}>
                      {t('board.switchOption', { id, count: open_count ?? 0 })}
                    </option>)}
                  </select>
                  <ChevronDownIcon />
                </div>
              ) : <span className="project-board" title={boardId}>{boardId}</span>}
            </>}
          </div>
          {(editLocked || readOnly) && <span className="toolbar-status">{readOnly ? t('lock.readOnly') : t('lock.locked')}</span>}
          {offline && <span className="toolbar-status" role="status">{t('app.offline')}</span>}
        </div>
        <div className="controls toolbar-actions">
          {import.meta.env.MODE !== 'demo' && <GitQuickCommit key={boardContentKey} boardId={boardId}
            refresh={gitRefresh} offline={offline} locked={locked || !board} onCommit={refreshGit}
            onSettings={(trigger) => showSettings('git', trigger)} />}
          <button
            className="icon-button lock-button"
            type="button"
            aria-label={readOnly ? readOnlyLabel : t('lock.lock')}
            aria-pressed={locked}
            title={lockLabel}
            disabled={readOnly || !profile.ready}
            onClick={toggleEditLock}
          >
            <LockIcon locked={locked} />
          </button>
          {diagnostics.length > 0 && (
            <button
              className="problems-toggle"
              data-warning={diagnostics.every(({ warning }) => warning) || undefined}
              type="button"
              aria-label={t(diagnostics.length === 1 ? 'board.diagnostics.one' : 'board.diagnostics.other', { count: diagnostics.length })}
              popoverTarget={problemsId}
              title={t('board.diagnostics.title')}
            >
              <AlertIcon />
              {diagnostics.length}
            </button>
          )}
          <button ref={gearRef} className="icon-button" type="button" aria-haspopup="dialog"
            aria-label={t('settings.title')} title={t('settings.title')} onClick={() => showSettings('profile')}>
            <SettingsIcon />
          </button>
        </div>
        {diagnostics.length > 0 && (
          <section className="problems" id={problemsId} aria-labelledby={problemsHeadingId} popover="auto">
            <h2 id={problemsHeadingId}>{t('board.diagnostics.title')}</h2>
            {invalidFiles.length > 0 && <p>{t('board.invalidFilesHelp')}</p>}
            <ul aria-labelledby={problemsHeadingId}>
              {diagnostics.map(({ path, error, warning }, index) => (
                <li key={`${path}-${index}`} data-warning={warning || undefined}>
                  <code>{path}</code> · <span>{t(warning ? 'board.diagnostics.warning' : 'board.diagnostics.error', { error })}</span>
                  {board && !locked && board.stray?.filter((task) => task.path === path).map((task) => (
                    <select key={task.id} aria-label={t('board.moveStray', { id: task.id })} value=""
                      onChange={(event) => void saveMove({ id: task.id, status: event.target.value, before: null })}>
                      <option value="" disabled>{t('board.moveStrayPlaceholder')}</option>
                      {board.columns.map((column) => <option key={column.id} value={column.id}>{column.name}</option>)}
                    </select>
                  ))}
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
              key={boardContentKey}
              board={board}
              fingerprint={snapshot?.fingerprint}
              linkedId={linkedTarget?.archived && linkedTarget.board === board.id ? linkedTarget.id : undefined}
              onClearLink={() => setLinkedTarget(undefined)}
              locked={locked}
              focusFilter={() => filterRef.current?.focus({ preventScroll: true })}
              onRestored={(id) => setHighlighted({ boardId: board.id, id })}
            />
          )}
        </div>
      )}

      <div className="filter-tools">
        <div className="filter-bar">
          <SearchIcon />
          <input
            ref={filterRef}
            type="search"
            aria-label={t('filter.label')}
            aria-keyshortcuts={shortcutsEnabled ? '/' : undefined}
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
        </div>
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
        {board && <ViewOptions view={view} cardFields={cardFields} tableOrder={tableOrder}
          hiddenFields={hiddenFields} idDisplay={prefs.task_id_display} sort={sort} boardSort={boardSort}
          fitColumns={fitColumns} columnWidth={fitColumns ? fittedWidth : firstColumnWidth}
          onFitColumnsChange={(fit) => profile.change({ board_fit_columns: { [board.id]: fit } })}
          onColumnWidthChange={changeBoardWidths}
          onBoardSortChange={(sort) => profile.change({ board_sort: { [board.id]: sort } })}
          disabled={preferencesDisabled} error={profile.error} onRetry={profile.retry}
          onChange={profile.change} onToggleTableField={toggleTableField} onSortChange={setSortOverride} />}
      </div>
      <div className="filter-help">
        <button type="button" className="filter-help-trigger" popoverTarget={filterHelpId}>
          {t('filter.help')}
        </button>
        <section id={filterHelpId} className="filter-help-popover" popover="auto" aria-labelledby={filterHelpHeadingId}>
          <h2 id={filterHelpHeadingId}>{t('filter.help')}</h2>
          <ul>
            <li>{t('filter.help.single')}</li>
            <li>{t('filter.help.range')}</li>
            <li>{t('filter.help.list')}</li>
            <li>{t('filter.help.fields')}</li>
            <li>{t('filter.help.exclude')}</li>
          </ul>
        </section>
      </div>

      {(!snapshot || !canSelectBoard) && !offline && <p className="notice" role="status">{t('board.loadingList')}</p>}
      {snapshot && canSelectBoard && !snapshot.error && boardId === undefined && <p className="notice">{t('board.empty')}</p>}
      {boardId !== undefined && !visible && !snapshot?.error && !offline && <p className="notice" role="status">{t('board.loading')}</p>}
      {snapshot?.error && (
        <p className="notice error" role="alert">{t('board.loadError', { error: snapshot.error })}</p>
      )}
      {boardId !== undefined && (
        <>
          <div className="view-panel" id={`${viewsId}-board-panel`} role="tabpanel" aria-busy={!board}
            aria-labelledby={`${viewsId}-board-tab`} hidden={view !== 'board'}>
            {visible && view === 'board' && (
              <BoardView
                key={visible.key}
                board={visible.board}
                locked={locked}
                dragDisabled={pendingMove !== null}
                onDragChange={(active) => { dragging.current = active }}
                query={query}
                hidden={boardHidden}
                revealedId={revealed?.id}
                cardFields={cardFields}
                boardSort={boardSort}
                columnSorts={columnSorts}
                boardRef={boardRef}
                columnWidths={boardWidths}
                fitWidth={fitColumns ? fittedWidth : undefined}
                onResizeStart={!preferencesDisabled && fitColumns ? () => resizeBoardColumn() : undefined}
                onResize={preferencesDisabled ? undefined : resizeBoardColumn}
                onColumnSortChange={preferencesDisabled ? undefined : (column, sort) =>
                  profile.change({ board_column_sort: { [visible.board.id]: { [column]: sort } } })}
                dateFormat={prefs.date_format}
                idDisplay={prefs.task_id_display}
                cardOpen={prefs.card_open}
                shortcutsEnabled={shortcutsEnabled}
                activityDisplay={prefs.activity_display}
                linkArrowSeconds={prefs.show_link_arrows === false ? 0 : prefs.link_arrow_seconds ?? 5}
                membersForAvatars={membersForAvatars}
                highlightedId={highlightedId}
                activity={snapshot?.activity}
                currentUser={profile.identity?.user}
                onSaved={(createdId) => {
                  if (createdId) setHighlighted({ boardId: visible.board.id, id: createdId })
                }}
                onHide={(id) => updateHidden(id, true)}
                onMove={saveMove}
                onOpenCard={openCard}
                removalFocus={() => filterRef.current}
              />
            )}
          </div>
          <div className="view-panel" id={`${viewsId}-table-panel`} role="tabpanel" aria-busy={!board}
            aria-labelledby={`${viewsId}-table-tab`} hidden={view !== 'table'}>
            {visible && view === 'table' && (
              <TableView
                key={visible.key}
                board={visible.board}
                query={query}
                sort={sort}
                fields={visibleTableColumns(tableOrder, hiddenFields)}
                idDisplay={prefs.task_id_display}
                cardOpen={prefs.card_open}
                dateFormat={prefs.date_format}
                columnWidths={prefs.column_widths}
                membersForAvatars={membersForAvatars}
                highlightedId={highlightedId}
                onResize={profile.ready ? (field, width) => profile.change({ column_widths: { [field]: width } }) : undefined}
                onSortChange={setSortOverride}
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
          covered={settings !== null}
          onClose={closeCard}
          onNavigate={navigateToLink}
        />
      )}
      {renumbered.length > 0 && !moveError && (
        <div className="move-toast info-toast" role="status">
          {renumbered.map((repair) => (
            <div key={repair.new_path}>{t('board.duplicateRenumbered', { old: repair.old_id, next: repair.new_id })}</div>
          ))}
        </div>
      )}
      {moveError && moveError.boardId === boardId && <p className="move-toast" role="alert">{moveError.message}</p>}
      {settings && <SettingsWindow section={settings} closing={settingsClosing} onSection={showSettings}
        onClose={closeSettings} reduceMotion={prefs.reduce_motion === true}
        onClosed={() => {
          setSettings(null)
          setSettingsClosing(false)
          const trigger = settingsTrigger.current
          settingsTrigger.current = null
          const destination = trigger?.getClientRects().length ? trigger : gearRef.current
          destination?.focus({ preventScroll: true })
        }}>
          {profile.error && (settings === 'profile' || settings === 'appearance') && <p className="editor-error" role="alert">
            {profile.error}{' '}<button type="button" onClick={profile.retry}>{t('people.retry')}</button>
          </p>}
          {settings === 'profile' && <ProfileSettings profile={profile} users={snapshot?.board?.users ?? []}
            boards={options} preferencesDisabled={preferencesDisabled} disabled={sharedDisabled} onSaved={refreshBoard} />}
          {settings === 'appearance' && <AppearanceSettings prefs={prefs}
            disabled={preferencesDisabled} onChange={updateAppearance} />}
          {settings === 'members' && <PeopleManager disabled={sharedDisabled} refresh={snapshot?.fingerprint} showAvatars={showAvatars}
            memberLink={memberLink} onFilter={filterMember} onChanged={(id, replacement) => {
              if (id && profile.browser === id) profile.chooseBrowser(replacement ?? null)
              else if (id && profile.identity?.user === id && replacement) profile.chooseBrowser(replacement)
              else profile.reload()
              refreshBoard()
            }} />}
          {settings === 'board' && <>
            {snapshot?.project && <ProjectNameSettings name={snapshot.project.configured_name}
              folder={snapshot.project.folder_name} disabled={locked || offline} onSaved={refreshBoard} />}
            <BoardManager refresh={snapshot?.fingerprint} disabled={locked || offline} onChanged={(id, replacement) => {
              if (id && replacement) {
                renameLocalBoard(id, replacement)
                profile.reload()
              }
              if (id !== undefined && id === boardId) {
                const url = withUrlParam(location.href, 'board', replacement ?? null)
                url.searchParams.delete('sort')
                if (!replacement) {
                  url.searchParams.delete('card')
                  setCardId(null)
                }
                history.replaceState(history.state, '', url)
                setPreferredBoardId(replacement ?? null)
                setSortOverride(undefined)
              }
              refreshBoard()
            }} />
            {board && <BoardSettings board={board} disabled={sharedDisabled} onSaved={refreshBoard} />}
          </>}
          {settings === 'git' && <GitPanel refresh={gitRefresh} offline={offline} locked={locked} onCommit={refreshGit} />}
          {settings === 'about' && <AboutSettings />}
      </SettingsWindow>}
    </main>
    </PriorityColors>
    </SettingsNavigation>
  )
}
