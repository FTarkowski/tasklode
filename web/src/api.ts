import { t } from './i18n/index.ts'
import type { BoardSort, ColumnSorts } from './boardSort.ts'
import type { DateFormat } from './cardDisplay.ts'
import type { ColumnWidths } from './columnWidths.ts'
import type { LocalCardChange } from './liveReload.ts'
import type { TableField, TableSort } from './tableSort.ts'
import type { CardField, TaskIdDisplay } from './viewFields.ts'

export interface BoardSummary {
  id: string
  path: string
  open_count?: number
}

export interface BoardList {
  project_name: string | null
  configured_name: string | null
  folder_name: string | null
  read_only: boolean
  boards: BoardSummary[]
}

export interface RepositoryOption {
  slug: string
  name: string
  warning?: string
  path?: string
}

export interface RepositoryList {
  repos: RepositoryOption[]
  pinned: string | null
}

export let repositorySlug: string | undefined

export function setRepository(slug: string) {
  repositorySlug = slug
}

export interface BoardSettingsData {
  version: string
  read_only: boolean
  default_board: string | null
  boards: (BoardSummary & { task_count: number })[]
}

export interface GitStatus {
  branch: string
  ahead: number
  behind: number
  dirty: string[]
  repository_wide: boolean
  task_ids: Record<string, string>
  id_prefix: string | null
  last_commit: { hash: string; subject: string; author: string; date: string } | null
}

export type GitRepositoryStatus = GitStatus & { path: string }
export type GitTarget = { board: string } | { repository: string }

export interface Card {
  path: string
  id: string
  title: string
  status: string
  area?: string | null
  assignees: string[]
  priority: string | null
  tags: string[]
  due: string | null
  start?: string | null
  scheduled_moves?: { at: string; to: string; from?: string }[]
  rank: string | null
  blocked_by?: string[]
  blocks?: string[]
  next_steps?: string[]
  previous_steps?: string[]
  ready?: boolean
  has_handoff?: boolean
  created?: string
  updated: string | null
  updated_by?: string
  version: string
}

export interface TaskDetails extends Card {
  created: string
  body: string
  notes?: { start: number; content_start: number; end: number }
}

export type TaskFields = Pick<Card, 'title' | 'status' | 'area' | 'priority' | 'assignees' | 'tags' | 'due' | 'start' | 'scheduled_moves'>

export interface TaskPatch {
  version: string
  fields?: Partial<TaskFields>
  body?: string
}

export interface InvalidFile {
  path: string
  error: string
  warning?: boolean
}

export type LinkTask = Pick<Card, 'id' | 'title' | 'version'> & { board: string; archived: boolean }
export type LinkKind = 'blocked_by' | 'next_steps'
export interface LinkChange {
  kind: LinkKind
  ids: string[]
  remove: boolean
}

export const statusColors = ['gray', 'blue', 'green', 'yellow', 'orange', 'red', 'pink', 'purple'] as const

export interface BoardColumn {
  id: string
  name: string
  color: (typeof statusColors)[number] | `#${string}` | null
  description: string | null
  limit: number | null
  auto_archive_days?: number
  review?: boolean
}

export interface StatusPatch {
  name?: string
  color?: string | null
  description?: string | null
  limit?: number | null
  auto_archive_days?: number | null
}

export interface NewStatus extends StatusPatch {
  id: string
}

export type MoveDirection = 'left' | 'right'

export interface BoardUser {
  id: string
  kind: 'human' | 'agent'
  name?: string | null
  email?: string | null
  github?: string | null
  gitlab?: string | null
}

export interface PersonUsage extends BoardUser {
  task_count: number
}

export interface UserImportCandidate extends BoardUser {
  noreply: boolean
}

type UserImportSelection = Pick<BoardUser, 'id' | 'name' | 'email'> & { keep_email: boolean }

export interface NewTask {
  title: string
  status: string
  area?: string
  priority?: string
  assignees?: string[]
  tags?: string[]
  due?: string
  description?: string
}

export interface CreatedTask {
  id: string
  path: string
}

export interface CardMove {
  id: string
  status: string
  before: string | null
}

export interface Board extends BoardSummary {
  read_only: boolean
  columns: BoardColumn[]
  agent_queue: AgentQueue
  config_version: string
  overrides: string[]
  done_statuses: string[]
  cards: Card[]
  archived_count: number
  invalid: InvalidFile[]
  /** Tasks whose status is not a column of the board. */
  stray?: { id: string; path: string; status: string }[]
  link_problems: InvalidFile[]
  link_tasks: LinkTask[]
  id_prefix: string
  fields: Record<'status' | 'assignees' | 'priority' | 'tags' | 'due' | 'title' | 'created' | 'area', string>
  priorities: string[]
  priority_colors: Record<string, NonNullable<BoardColumn['color']>>
  priority_animations: Record<string, boolean>
  priority_defaults: Record<string, { color: NonNullable<BoardColumn['color']>; animate: boolean }>
  areas?: string[]
  users: BoardUser[]
}

export interface AgentQueue {
  respect_blocked_by: boolean
  columns: string[] | null
  status: string | null
}

export class RequestError extends Error {
  readonly status: number

  constructor(status: number, message: string) {
    super(message)
    this.status = status
  }
}

async function request(path: string, options: RequestInit): Promise<Response> {
  const headers = new Headers(options.headers)
  if (repositorySlug && path !== '/api/repositories') {
    headers.set('X-Tasklode-Repository', repositorySlug)
  }
  const response = import.meta.env.MODE === 'demo'
    ? await (await import('./demo/backend.ts')).demoRequest(path, { ...options, headers })
    : await fetch(path, { ...options, headers })

  if (response.headers.get('Content-Type')?.startsWith('text/html')) {
    throw new RequestError(response.status, t('request.html'))
  }

  if (!response.ok) {
    const message = (await response.text()).trim()
    throw new RequestError(response.status, message || t('request.httpError', { status: response.status }))
  }

  return response
}

async function getJson<T>(path: string, signal?: AbortSignal): Promise<T> {
  const response = await request(path, { signal, cache: 'no-store' })
  return response.json()
}

export function getBoards(signal?: AbortSignal): Promise<BoardList> {
  return getJson('/api/boards', signal)
}

export function getRepositories(): Promise<RepositoryList | null> {
  return getJson('/api/repositories')
}

export function getGit(board: string | undefined, signal: AbortSignal): Promise<GitStatus> {
  const query = board === undefined ? '' : `?${new URLSearchParams({ board })}`
  return getJson(`/api/git${query}`, signal)
}

export function getGitRepositories(signal: AbortSignal): Promise<GitRepositoryStatus[]> {
  return getJson('/api/git/repositories', signal)
}

export function getBoard(id: string, signal?: AbortSignal): Promise<Board> {
  return getJson(`/api/boards/${encodeURIComponent(id)}`, signal)
}

export function getArchivedCards(id: string, signal: AbortSignal): Promise<Card[]> {
  return getJson(`/api/boards/${encodeURIComponent(id)}/archived`, signal)
}

export interface Renumbered {
  old_id: string
  new_id: string
  old_path: string
  new_path: string
}

export function getChanges(since: string | undefined, signal: AbortSignal): Promise<{ fingerprint: string; renumbered?: Renumbered[] }> {
  const query = since === undefined ? '' : `?since=${encodeURIComponent(since)}`
  return getJson(`/api/changes${query}`, signal)
}

const writes = { pending: 0, revision: 0 }
// shortcut: bulk writes match changed fields, return per-file versions if overlapping edits need exact attribution.
const localCardChanges: LocalCardChange[] = []

export function writeActivity(): Readonly<typeof writes> {
  return writes
}

export function takeLocalCardChanges(): LocalCardChange[] {
  return localCardChanges.splice(0)
}

async function write(path: string, method: 'PATCH' | 'POST' | 'DELETE' | 'PUT', body?: object, options?: {
  keepalive?: boolean
  cardChange?: LocalCardChange
}): Promise<Response> {
  writes.pending++
  writes.revision++
  try {
    const response = await request(path, {
      method,
      keepalive: options?.keepalive,
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(body),
    })
    if (options?.cardChange) localCardChanges.push(options.cardChange)
    return response
  } finally {
    writes.pending--
  }
}

export async function commitTasks(message: string, target: GitTarget, preview: string[], excluded: Set<string>): Promise<void> {
  await write(`/api/git/commit?${new URLSearchParams(target)}`, 'POST', { message, preview, excluded: [...excluded] })
}

export async function updateStatus(board: string, id: string, patch: StatusPatch): Promise<void> {
  const query = new URLSearchParams({ board })
  await write(`/api/statuses/${encodeURIComponent(id)}?${query}`, 'PATCH', patch)
}

export async function addArea(board: string, name: string): Promise<string[]> {
  const query = new URLSearchParams({ board })
  const response = await write(`/api/areas?${query}`, 'POST', { name })
  return response.json()
}

export async function changeArea(board: string, name: string, replacement: string | null): Promise<string[]> {
  const query = new URLSearchParams({ board })
  const response = await write(`/api/areas?${query}`, 'PATCH', { name, replacement }, {
    cardChange: (_, before, after) => before.area === name && (after.area ?? null) === replacement && name !== replacement,
  })
  return response.json()
}

export function getPeople(signal: AbortSignal): Promise<PersonUsage[]> {
  return getJson('/api/users', signal)
}

export function getPeopleImport(signal: AbortSignal): Promise<UserImportCandidate[]> {
  return getJson('/api/users/import', signal)
}

export async function importPeople(selected: UserImportSelection[]): Promise<void> {
  await write('/api/users/import', 'POST', selected)
}

export async function addPerson(person: BoardUser): Promise<void> {
  await write('/api/users', 'POST', person)
}

export async function changePerson(id: string, patch: { id: string } | Partial<Omit<BoardUser, 'id'>>): Promise<void> {
  await write(`/api/users/${encodeURIComponent(id)}`, 'PATCH', patch, 'id' in patch && patch.id !== id ? {
    cardChange: (_, before, after) => before.assignees.includes(id) && after.assignees.includes(patch.id) && !after.assignees.includes(id),
  } : undefined)
}

export async function removePerson(id: string, clear: boolean): Promise<void> {
  await write(`/api/users/${encodeURIComponent(id)}?clear=${clear}`, 'DELETE', undefined, {
    cardChange: (_, before, after) => before.assignees.includes(id) && !after.assignees.includes(id),
  })
}

export async function createStatus(board: string, status: NewStatus): Promise<void> {
  const query = new URLSearchParams({ board })
  await write(`/api/statuses?${query}`, 'POST', status)
}

export async function deleteStatus(board: string, id: string): Promise<void> {
  const query = new URLSearchParams({ board })
  await write(`/api/statuses/${encodeURIComponent(id)}?${query}`, 'DELETE')
}

export async function moveStatus(board: string, id: string, direction: MoveDirection): Promise<void> {
  const query = new URLSearchParams({ board })
  await write(`/api/statuses/${encodeURIComponent(id)}/move?${query}`, 'POST', { direction })
}

export interface Identity {
  user: string | null
  source: 'git' | 'browser' | null
}

export type CardOpen = 'double_click' | 'single_click'
export type ActivityDisplay = 'highlight_and_label' | 'label' | 'off'

export interface Preferences {
  theme?: 'tasklode' | 'github'
  style?: 'outlined' | 'elevated'
  mode?: 'system' | 'dark' | 'light'
  language?: 'en'
  reduce_motion?: boolean
  show_avatars?: boolean
  card_open?: CardOpen
  shortcuts_enabled?: boolean
  activity_display?: ActivityDisplay
  show_link_arrows?: boolean
  link_arrow_seconds?: number
  edit_locked?: boolean
  home_board?: string | null
  default_view?: Record<string, 'board' | 'table'>
  hidden_columns?: Record<string, string[]>
  hidden_fields?: Record<string, string[]>
  column_widths?: ColumnWidths
  board_fit_columns?: Record<string, boolean>
  board_column_widths?: Record<string, Record<string, number>>
  table_sort?: Record<string, TableSort>
  board_sort?: Record<string, BoardSort>
  board_column_sort?: ColumnSorts
  card_fields?: CardField[]
  table_column_order?: TableField[]
  task_id_display?: TaskIdDisplay
  date_format?: DateFormat
}

function profileQuery(browser: string | null, user?: string) {
  const params = new URLSearchParams()
  if (browser) params.set('browser', browser)
  if (user) params.set('user', user)
  return `?${params}`
}

export function getMe(browser: string | null, signal: AbortSignal): Promise<Identity> {
  return getJson(`/api/me${profileQuery(browser)}`, signal)
}

export function getPreferences(browser: string | null, user: string, signal: AbortSignal): Promise<Preferences> {
  return getJson(`/api/me/preferences${profileQuery(browser, user)}`, signal)
}

export async function savePreferences(browser: string | null, user: string, patch: Preferences): Promise<void> {
  await write(`/api/me/preferences${profileQuery(browser, user)}`, 'PUT', patch, { keepalive: true })
}

export function getAbout(signal: AbortSignal): Promise<{ version: string; path: string; read_only: boolean }> {
  return getJson('/api/about', signal)
}

export async function addPriority(board: string, name: string, color?: string | null, animate?: boolean): Promise<void> {
  const query = new URLSearchParams({ board })
  await write(`/api/priorities?${query}`, 'POST', { name, color, animate })
}

export async function renamePriority(board: string, id: string, name: string, color?: string | null, animate?: boolean | null): Promise<void> {
  const query = new URLSearchParams({ board, id })
  await write(`/api/priorities?${query}`, 'PATCH', { name, color, animate }, id === name ? undefined : {
    cardChange: (_, before, after) => before.priority === id && after.priority === name,
  })
}

export async function movePriority(board: string, id: string, direction: MoveDirection): Promise<void> {
  const query = new URLSearchParams({ board, id })
  await write(`/api/priorities/move?${query}`, 'POST', { direction })
}

export async function removePriority(board: string, id: string): Promise<void> {
  const query = new URLSearchParams({ board, id, clear: 'true' })
  await write(`/api/priorities?${query}`, 'DELETE', undefined, {
    cardChange: (_, before, after) => before.priority === id && after.priority === null,
  })
}

export async function updateProjectName(name: string): Promise<void> {
  await write('/api/settings/name', 'PATCH', { name })
}

export async function updateIdPrefix(id_prefix: string): Promise<void> {
  await write('/api/settings/id-prefix', 'PATCH', { id_prefix })
}

export async function updateAgentQueue(board: string, version: string, queue: AgentQueue): Promise<void> {
  const query = new URLSearchParams({ board })
  await write(`/api/settings/agent-queue?${query}`, 'PUT', { version, ...queue })
}

export type BoardSettingsGroup = 'areas' | 'columns' | 'priorities' | 'agent_queue'

export async function updateBoardOverride(board: string, version: string, group: BoardSettingsGroup, customize: boolean): Promise<void> {
  await write('/api/settings/board-override', 'PUT', { board, version, group, customize })
}

export function getBoardSettings(signal: AbortSignal): Promise<BoardSettingsData> {
  return getJson('/api/settings/boards', signal)
}

export async function changeBoard(method: 'POST' | 'PATCH' | 'DELETE', change: {
  version: string
  id: string
  path?: string
  replacement?: string
}): Promise<void> {
  await write('/api/settings/boards', method, change)
}

export interface BoardImportPreview {
  id: string
  format: string
  source_version: string
  warnings: { line: number, reason: string }[]
  columns: Record<string, number>
  skipped: number
  problems: number
}

export async function importBoard(data: FormData, version: string, preview?: BoardImportPreview): Promise<BoardImportPreview> {
  const response = await write('/api/settings/board-import', 'POST', {
    path: String(data.get('path')).trim(),
    id: String(data.get('id')).trim() || null,
    format: data.get('format') || null,
    mark_migrated: data.has('mark_migrated'),
    version,
    source_version: preview?.source_version,
  })
  return response.json()
}

let actor: string | null = null

export function setTaskActor(user: string | null) {
  actor = user
}

export function taskActor(): string | null {
  return actor
}

function attributed(path: string) {
  return actor ? `${path}?as=${encodeURIComponent(actor)}` : path
}

export async function moveCard(boardId: string, move: CardMove): Promise<void> {
  await write(attributed(`/api/boards/${encodeURIComponent(boardId)}/move`), 'POST', move, {
    // A move may also assign ranks to existing cards in the destination.
    cardChange: (id, before, after) => id === boardId && after.status === move.status &&
      (before.rank !== after.rank || after.id === move.id && before.status !== after.status),
  })
}

export async function archiveColumn(boardId: string, status: string): Promise<{ archived: number }> {
  const response = await write(attributed(`/api/boards/${encodeURIComponent(boardId)}/columns/${encodeURIComponent(status)}/archive`), 'POST')
  return response.json()
}

export async function createTask(boardId: string, task: NewTask): Promise<CreatedTask> {
  const response = await write(attributed(`/api/boards/${encodeURIComponent(boardId)}/tasks`), 'POST', task)
  return response.json()
}

function taskPath(board: string, id: string): string {
  return `/api/boards/${encodeURIComponent(board)}/tasks/${encodeURIComponent(id)}`
}

export function getTask(board: string, id: string, signal?: AbortSignal): Promise<TaskDetails> {
  return getJson(taskPath(board, id), signal)
}

export async function updateTask(board: string, id: string, patch: TaskPatch): Promise<TaskDetails> {
  return writeTaskEdit(taskPath(board, id), 'PATCH', patch)
}

export async function updateTaskLinks(board: string, id: string, version: string, change: LinkChange): Promise<void> {
  await write(attributed(`${taskPath(board, id)}/links`), 'PATCH', { version, change })
}

export async function addNote(board: string, id: string, note: { version: string; text: string }): Promise<TaskDetails> {
  return writeTaskEdit(`${taskPath(board, id)}/notes`, 'POST', note)
}

async function writeTaskEdit(path: string, method: 'PATCH' | 'POST', body: object): Promise<TaskDetails> {
  // Defer board loads until the response version is available for comparison.
  writes.pending++
  try {
    const response = await write(attributed(path), method, body)
    const task: TaskDetails = await response.json()
    const { path: taskPath, version } = task
    localCardChanges.push((_, __, after) => after.path === taskPath && after.version === version)
    return task
  } finally {
    writes.pending--
  }
}

export async function copyTask(board: string, id: string, status: string): Promise<CreatedTask> {
  const response = await write(attributed(`${taskPath(board, id)}/copy`), 'POST', { status })
  return response.json()
}

export async function archiveTask(board: string, id: string): Promise<void> {
  await write(attributed(`${taskPath(board, id)}/archive`), 'POST')
}

export async function restoreTask(board: string, id: string): Promise<void> {
  await write(attributed(`${taskPath(board, id)}/restore`), 'POST')
}

export async function openTaskFile(board: string, id: string): Promise<void> {
  await write(`${taskPath(board, id)}/open`, 'POST')
}
