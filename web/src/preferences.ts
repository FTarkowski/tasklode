import { useEffect, useLayoutEffect, useRef, useState } from 'react'
import { getMe, getPreferences, repositorySlug, savePreferences, setTaskActor } from './api.ts'
import type { Identity, Preferences } from './api.ts'
import { parseDateFormat } from './cardDisplay.ts'
import { parseBoardSort } from './boardSort.ts'
import { readBoardColumnWidths, readColumnWidths } from './columnWidths.ts'
import { t } from './i18n/index.ts'
import { tableFields } from './tableSort.ts'
import { allCardFields, readFieldList } from './viewFields.ts'

const browserKey = 'tasklode-browser-member'
const boardFitColumnsKey = 'tasklode-board-fit-columns'
const boardColumnWidthsKey = 'tasklode-board-column-widths'
const columnWidthsKey = 'tasklode-column-widths'
const homeBoardKey = 'tasklode-home-board'
const cardFieldsKey = 'tasklode-card-fields'
const tableColumnOrderKey = 'tasklode-table-column-order'
const dateFormatKey = 'tasklode-date-format'
const taskIdDisplayKey = 'tasklode-task-id-display'
const cardOpenKey = 'tasklode-card-open'
const shortcutsEnabledKey = 'tasklode-shortcuts-enabled'
const activityDisplayKey = 'tasklode-activity-display'
const linkArrowsKey = 'tasklode-show-link-arrows'
const linkArrowSecondsKey = 'tasklode-link-arrow-seconds'
const showAvatarsKey = 'tasklode-show-avatars'
const boardSortKey = 'tasklode-board-sort'

export function readLocal(key: string) {
  try {
    return localStorage.getItem(storageKey(key))
  } catch {
    return null
  }
}

export function saveLocal(key: string, value: string | null) {
  try {
    key = storageKey(key)
    if (value === null) localStorage.removeItem(key)
    else localStorage.setItem(key, value)
  } catch {
    // The preference still applies for this page.
  }
}

function storageKey(key: string) {
  return repositorySlug && !key.endsWith('-cache')
    ? `${key}:repo:${repositorySlug}`
    : key
}

export function renamePreferenceKey(map: Record<string, unknown> | undefined, id: string, replacement: string) {
  if (!map || id === replacement || !Object.hasOwn(map, id)) return
  Object.defineProperty(map, replacement, { value: map[id], enumerable: true, configurable: true, writable: true })
  delete map[id]
}

export function renameLocalBoard(id: string, replacement: string) {
  if (id === replacement) return
  for (const prefix of ['tasklode-view', 'tasklode-table-sort', 'tasklode-hidden-columns',
    'tasklode-view-fields:board', 'tasklode-view-fields:table']) {
    const key = `${prefix}:${id}`
    const value = readLocal(key)
    if (value !== null) {
      saveLocal(`${prefix}:${replacement}`, value)
      saveLocal(key, null)
    }
  }
  if (readLocal(homeBoardKey) === id) saveLocal(homeBoardKey, replacement)
  for (const key of [boardFitColumnsKey, boardColumnWidthsKey, boardSortKey]) {
    const raw = readLocal(key)
    if (!raw) continue
    try {
      const data = JSON.parse(raw)
      const maps = key === boardSortKey ? [data?.board_sort, data?.board_column_sort] : [data]
      for (const map of maps) renamePreferenceKey(map, id, replacement)
      saveLocal(key, JSON.stringify(data))
    } catch {
      // Ignore unavailable or malformed browser preferences.
    }
  }
}

export function localList(key: string): string[] {
  try {
    const value: unknown = JSON.parse(readLocal(key) ?? '[]')
    return Array.isArray(value) ? value.filter((item): item is string => typeof item === 'string') : []
  } catch {
    return []
  }
}

function readLocalBoardSorts(): Pick<Preferences, 'board_sort' | 'board_column_sort'> {
  function entries(value: unknown): [string, unknown][] {
    return value !== null && typeof value === 'object' && !Array.isArray(value) ? Object.entries(value) : []
  }
  try {
    const data = JSON.parse(readLocal(boardSortKey) ?? '{}')
    return {
      board_sort: Object.fromEntries(entries(data?.board_sort).map(([id, sort]) => [id, parseBoardSort(sort) ?? 'manual'])),
      board_column_sort: Object.fromEntries(entries(data?.board_column_sort).map(([id, columns]) =>
        [id, Object.fromEntries(entries(columns).map(([status, sort]) => [status, parseBoardSort(sort)]))],
      )),
    }
  } catch {
    return {}
  }
}

function readLocalBoardFitColumns(): Record<string, boolean> {
  try {
    const data: unknown = JSON.parse(readLocal(boardFitColumnsKey) ?? '{}')
    if (!data || typeof data !== 'object' || Array.isArray(data)) return {}
    return Object.fromEntries(Object.entries(data).filter(([, value]) => typeof value === 'boolean'))
  } catch {
    return {}
  }
}

function localAppearance(): Preferences {
  const mode = readLocal('tasklode-mode')
  const activityDisplay = readLocal(activityDisplayKey)
  const linkArrowSeconds = Number(readLocal(linkArrowSecondsKey))
  return {
    ...readLocalBoardSorts(),
    theme: readLocal('tasklode-theme') === 'github' ? 'github' : 'tasklode',
    style: readLocal('tasklode-style') === 'elevated' ? 'elevated' : 'outlined',
    mode: mode === 'dark' || mode === 'light' ? mode : 'system',
    language: 'en',
    reduce_motion: readLocal('tasklode-reduce-motion') === 'true',
    show_avatars: readLocal(showAvatarsKey) === 'true',
    card_open: readLocal(cardOpenKey) === 'single_click' ? 'single_click' : 'double_click',
    shortcuts_enabled: readLocal(shortcutsEnabledKey) !== 'false',
    activity_display: activityDisplay === 'label' || activityDisplay === 'off' ? activityDisplay : 'highlight_and_label',
    show_link_arrows: readLocal(linkArrowsKey) !== 'false',
    link_arrow_seconds: Number.isInteger(linkArrowSeconds) && linkArrowSeconds >= 1 && linkArrowSeconds <= 30
      ? linkArrowSeconds : undefined,
    edit_locked: readLocal('tasklode-edit-locked') === 'true',
    home_board: readLocal(homeBoardKey),
    column_widths: readColumnWidths(readLocal(columnWidthsKey)),
    board_column_widths: readBoardColumnWidths(readLocal(boardColumnWidthsKey)),
    board_fit_columns: readLocalBoardFitColumns(),
    card_fields: readFieldList(readLocal(cardFieldsKey), allCardFields),
    table_column_order: readFieldList(readLocal(tableColumnOrderKey), tableFields),
    date_format: parseDateFormat(readLocal(dateFormatKey)) ?? 'short',
    task_id_display: readLocal(taskIdDisplayKey) === 'full' ? 'full' : 'short',
  }
}

export function mergePreferences(previous: Preferences, patch: Preferences): Preferences {
  const result = { ...previous, ...patch }
  if (patch.default_view) result.default_view = { ...previous.default_view, ...patch.default_view }
  if (patch.hidden_columns) result.hidden_columns = { ...previous.hidden_columns, ...patch.hidden_columns }
  if (patch.hidden_fields) result.hidden_fields = { ...previous.hidden_fields, ...patch.hidden_fields }
  if (patch.column_widths) result.column_widths = { ...previous.column_widths, ...patch.column_widths }
  if (patch.board_fit_columns) result.board_fit_columns = { ...previous.board_fit_columns, ...patch.board_fit_columns }
  if (patch.board_column_widths) {
    result.board_column_widths = {
      ...previous.board_column_widths,
      ...Object.fromEntries(Object.entries(patch.board_column_widths).map(([board, widths]) =>
        [board, { ...previous.board_column_widths?.[board], ...widths }],
      )),
    }
  }
  if (patch.table_sort) result.table_sort = { ...previous.table_sort, ...patch.table_sort }
  if (patch.board_sort) result.board_sort = { ...previous.board_sort, ...patch.board_sort }
  if (patch.board_column_sort) {
    result.board_column_sort = {
      ...previous.board_column_sort,
      ...Object.fromEntries(Object.entries(patch.board_column_sort).map(([board, sorts]) =>
        [board, { ...previous.board_column_sort?.[board], ...sorts }],
      )),
    }
  }
  return result
}

type Queue = {
  user: string
  browser: string | null
  pending?: Preferences
  saving: boolean
  timer?: number
}

export function usePreferences(refresh: number, fingerprint: string | undefined, readOnly: boolean) {
  const [browser, setBrowser] = useState(() => readLocal(browserKey))
  const [identity, setIdentity] = useState<Identity | null>(null)
  const [stored, setStored] = useState<{ user: string | null | undefined; prefs: Preferences }>(() => ({
    user: undefined,
    prefs: localAppearance(),
  }))
  const [loadError, setLoadError] = useState('')
  const [saveError, setSaveError] = useState<{ user: string; message: string }>()
  const [revision, setRevision] = useState(0)
  const queues = useRef(new Map<string, Queue>())
  const loaded = useRef<{ user: string | null; fingerprint?: string } | undefined>(undefined)
  const edits = useRef(0)

  useEffect(() => {
    const controller = new AbortController()
    async function load() {
      try {
        const next = await getMe(browser, controller.signal)
        if (controller.signal.aborted) return
        setIdentity(next)
        setTaskActor(next.user)
        const previous = loaded.current
        const sameUser = previous?.user === next.user
        const queue = next.user ? queues.current.get(next.user) : undefined
        if (sameUser && (next.user === null || previous.fingerprint === fingerprint || queue?.saving || queue?.pending)) {
          setLoadError('')
          return
        }
        const ticket = edits.current
        const data = next.user ? await getPreferences(browser, next.user, controller.signal) : localAppearance()
        if (controller.signal.aborted || (sameUser && edits.current !== ticket)) return
        loaded.current = { user: next.user, fingerprint }
        setStored({ user: next.user, prefs: mergePreferences(data, queue?.pending ?? {}) })
        setLoadError('')
      } catch (failure) {
        if (!controller.signal.aborted) setLoadError(failure instanceof Error ? failure.message : t('settings.loadPreferencesError'))
      }
    }
    void load()
    return () => controller.abort()
  }, [browser, refresh, fingerprint, revision])

  const ready = identity !== null && stored.user === identity.user
  const prefs = ready || !identity ? stored.prefs : {}

  useLayoutEffect(() => {
    if (!ready) return
    const root = document.documentElement
    root.dataset.theme = prefs.theme ?? 'tasklode'
    root.dataset.mode = prefs.mode ?? 'system'
    root.dataset.style = prefs.style ?? 'outlined'
    root.toggleAttribute('data-reduce-motion', prefs.reduce_motion === true)
    saveLocal('tasklode-theme-cache', root.dataset.theme)
    saveLocal('tasklode-mode-cache', root.dataset.mode)
    saveLocal('tasklode-style-cache', root.dataset.style)
  }, [ready, prefs.theme, prefs.mode, prefs.style, prefs.reduce_motion])

  useEffect(() => {
    const pending = queues.current
    const saveBeforeLeaving = () => {
      for (const queue of pending.values()) void flush(queue)
    }
    window.addEventListener('pagehide', saveBeforeLeaving)
    return () => window.removeEventListener('pagehide', saveBeforeLeaving)
  }, [])

  async function flush(current: Queue) {
    if (current.saving || !current.pending) return
    const patch = current.pending
    current.pending = undefined
    current.saving = true
    try {
      await savePreferences(current.browser, current.user, patch)
      setSaveError((previous) => previous?.user === current.user ? undefined : previous)
    } catch (failure) {
      current.pending = mergePreferences(patch, current.pending ?? {})
      setSaveError({
        user: current.user,
        message: t('settings.savePreferencesError', {
          error: failure instanceof Error ? failure.message : t('request.incomplete'),
        }),
      })
      return
    } finally {
      current.saving = false
    }
    if (current.pending) void flush(current)
    else queues.current.delete(current.user)
  }

  function change(patch: Preferences) {
    if (!ready && identity?.user) return
    edits.current++
    setStored((previous) => ({ ...previous, prefs: mergePreferences(previous.prefs, patch) }))
    const user = identity?.user
    if (user === null && patch.home_board !== undefined) saveLocal(homeBoardKey, patch.home_board)
    if (user === null) {
      if (patch.board_sort || patch.board_column_sort) {
        const { board_sort, board_column_sort } = mergePreferences(readLocalBoardSorts(), patch)
        saveLocal(boardSortKey, JSON.stringify({ board_sort, board_column_sort }))
      }
      if (patch.board_fit_columns) {
        saveLocal(boardFitColumnsKey, JSON.stringify({ ...readLocalBoardFitColumns(), ...patch.board_fit_columns }))
      }
      if (patch.board_column_widths) {
        const previous = { board_column_widths: readBoardColumnWidths(readLocal(boardColumnWidthsKey)) }
        saveLocal(boardColumnWidthsKey, JSON.stringify(mergePreferences(previous, patch).board_column_widths))
      }
      if (patch.card_fields) saveLocal(cardFieldsKey, JSON.stringify(patch.card_fields))
      if (patch.table_column_order) saveLocal(tableColumnOrderKey, JSON.stringify(patch.table_column_order))
      if (patch.date_format) saveLocal(dateFormatKey, patch.date_format)
      if (patch.task_id_display) saveLocal(taskIdDisplayKey, patch.task_id_display)
      if (patch.card_open) saveLocal(cardOpenKey, patch.card_open)
      if (patch.shortcuts_enabled !== undefined) saveLocal(shortcutsEnabledKey, String(patch.shortcuts_enabled))
      if (patch.show_link_arrows !== undefined) saveLocal(linkArrowsKey, String(patch.show_link_arrows))
      if (patch.link_arrow_seconds !== undefined) saveLocal(linkArrowSecondsKey, String(patch.link_arrow_seconds))
      if (patch.activity_display) saveLocal(activityDisplayKey, patch.activity_display)
      if (patch.show_avatars !== undefined) saveLocal(showAvatarsKey, String(patch.show_avatars))
    }
    if (identity?.user === null && patch.column_widths) {
      const widths = readColumnWidths(readLocal(columnWidthsKey))
      saveLocal(columnWidthsKey, JSON.stringify({ ...widths, ...patch.column_widths }))
    }
    if (!user || readOnly) return
    const current = queues.current.get(user) ?? { user, browser, saving: false }
    current.browser = browser
    queues.current.set(user, current)
    current.pending = mergePreferences(current.pending ?? {}, patch)
    window.clearTimeout(current.timer)
    current.timer = window.setTimeout(() => { void flush(current) }, 250)
  }

  function chooseBrowser(user: string | null) {
    saveLocal(browserKey, user)
    setBrowser(user)
    if (identity?.source !== 'git' && user !== browser) {
      setIdentity(null)
      setTaskActor(null)
    }
    reload()
  }

  function reload() {
    loaded.current = undefined
    setRevision((value) => value + 1)
  }

  return {
    identity, browser, prefs, change, chooseBrowser, reload, ready,
    error: loadError || (saveError?.user === identity?.user ? saveError?.message ?? '' : ''),
    retry: () => {
      const current = identity?.user ? queues.current.get(identity.user) : undefined
      if (current?.pending) void flush(current)
      else reload()
    },
  }
}
