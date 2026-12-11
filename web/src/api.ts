import { t } from './i18n/index.ts'

export interface BoardSummary {
  id: string
}

export interface GitStatus {
  branch: string
  ahead: number
  behind: number
  dirty: string[]
  id_prefix: string | null
  last_commit: { hash: string; subject: string; author: string; date: string } | null
}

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
  rank: string | null
  updated: string | null
}

export interface TaskDetails extends Card {
  created: string
  body: string
  version: string
  notes?: { start: number; content_start: number; end: number }
}

export type TaskFields = Pick<Card, 'title' | 'status' | 'area' | 'priority' | 'assignees' | 'tags' | 'due'>

export interface TaskPatch {
  version: string
  fields?: Partial<TaskFields>
  body?: string
}

export interface InvalidFile {
  path: string
  error: string
}

export const statusColors = ['gray', 'blue', 'green', 'yellow', 'orange', 'red', 'pink', 'purple'] as const

export interface BoardColumn {
  id: string
  name: string
  color: (typeof statusColors)[number] | `#${string}` | null
  description: string | null
  limit: number | null
}

export interface StatusPatch {
  name?: string
  color?: string | null
  description?: string | null
  limit?: number | null
}

export interface NewStatus extends Omit<StatusPatch, 'limit'> {
  id: string
}

export type MoveDirection = 'left' | 'right'

export interface BoardUser {
  id: string
  kind: 'human' | 'agent'
  name?: string | null
}

export interface PersonUsage extends BoardUser {
  task_count: number
}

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
  cards: Card[]
  archived_count: number
  invalid: InvalidFile[]
  priorities: string[]
  areas?: string[]
  users: BoardUser[]
}

export class RequestError extends Error {
  readonly status: number

  constructor(status: number, message: string) {
    super(message)
    this.status = status
  }
}

async function request(path: string, options: RequestInit): Promise<Response> {
  const response = await fetch(path, options)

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

export function getBoards(signal?: AbortSignal): Promise<BoardSummary[]> {
  return getJson('/api/boards', signal)
}

export function getGit(signal?: AbortSignal): Promise<GitStatus> {
  return getJson('/api/git', signal)
}

export function getBoard(id: string, signal?: AbortSignal): Promise<Board> {
  return getJson(`/api/boards/${encodeURIComponent(id)}`, signal)
}

export function getArchivedCards(id: string, signal: AbortSignal): Promise<Card[]> {
  return getJson(`/api/boards/${encodeURIComponent(id)}/archived`, signal)
}

export function getChanges(since: string | undefined, signal: AbortSignal): Promise<{ fingerprint: string }> {
  const query = since === undefined ? '' : `?since=${encodeURIComponent(since)}`
  return getJson(`/api/changes${query}`, signal)
}

const writes = { pending: 0, revision: 0 }

export function writeActivity(): Readonly<typeof writes> {
  return writes
}

async function write(path: string, method: 'PATCH' | 'POST' | 'DELETE', body?: object): Promise<Response> {
  writes.pending++
  writes.revision++
  try {
    return await request(path, {
      method,
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(body),
    })
  } finally {
    writes.pending--
  }
}

export async function commitTasks(message: string): Promise<void> {
  await write('/api/git/commit', 'POST', { message })
}

export async function updateStatus(id: string, patch: StatusPatch): Promise<void> {
  await write(`/api/statuses/${encodeURIComponent(id)}`, 'PATCH', patch)
}

export async function addArea(name: string): Promise<string[]> {
  const response = await write('/api/areas', 'POST', { name })
  return response.json()
}

export async function changeArea(name: string, replacement: string | null): Promise<string[]> {
  const response = await write('/api/areas', 'PATCH', { name, replacement })
  return response.json()
}

export function getPeople(signal: AbortSignal): Promise<PersonUsage[]> {
  return getJson('/api/users', signal)
}

export async function addPerson(person: BoardUser): Promise<void> {
  await write('/api/users', 'POST', person)
}

export async function changePerson(id: string, patch: { id: string } | { name: string | null; kind: BoardUser['kind'] }): Promise<void> {
  await write(`/api/users/${encodeURIComponent(id)}`, 'PATCH', patch)
}

export async function removePerson(id: string, clear: boolean): Promise<void> {
  await write(`/api/users/${encodeURIComponent(id)}?clear=${clear}`, 'DELETE')
}

export async function createStatus(status: NewStatus): Promise<void> {
  await write('/api/statuses', 'POST', status)
}

export async function deleteStatus(id: string): Promise<void> {
  await write(`/api/statuses/${encodeURIComponent(id)}`, 'DELETE')
}

export async function moveStatus(id: string, direction: MoveDirection): Promise<void> {
  await write(`/api/statuses/${encodeURIComponent(id)}/move`, 'POST', { direction })
}

export async function moveCard(boardId: string, move: CardMove): Promise<void> {
  await write(`/api/boards/${encodeURIComponent(boardId)}/move`, 'POST', move)
}

export async function archiveColumn(boardId: string, status: string): Promise<{ archived: number }> {
  const response = await write(`/api/boards/${encodeURIComponent(boardId)}/columns/${encodeURIComponent(status)}/archive`, 'POST')
  return response.json()
}

export async function createTask(boardId: string, task: NewTask): Promise<CreatedTask> {
  const response = await write(`/api/boards/${encodeURIComponent(boardId)}/tasks`, 'POST', task)
  return response.json()
}

function taskPath(board: string, id: string): string {
  return `/api/boards/${encodeURIComponent(board)}/tasks/${encodeURIComponent(id)}`
}

export function getTask(board: string, id: string, signal?: AbortSignal): Promise<TaskDetails> {
  return getJson(taskPath(board, id), signal)
}

// shortcut: the UI leaves task writes unattributed, pass the active person when the UI has an identity.
export async function updateTask(board: string, id: string, patch: TaskPatch): Promise<TaskDetails> {
  const response = await write(taskPath(board, id), 'PATCH', patch)
  return response.json()
}

export async function addNote(board: string, id: string, note: { version: string; text: string }): Promise<TaskDetails> {
  const response = await write(`${taskPath(board, id)}/notes`, 'POST', note)
  return response.json()
}

export async function copyTask(board: string, id: string, status: string): Promise<CreatedTask> {
  const response = await write(`${taskPath(board, id)}/copy`, 'POST', { status })
  return response.json()
}

export async function archiveTask(board: string, id: string): Promise<void> {
  await write(`${taskPath(board, id)}/archive`, 'POST')
}

export async function restoreTask(board: string, id: string): Promise<void> {
  await write(`${taskPath(board, id)}/restore`, 'POST')
}

export async function openTaskFile(board: string, id: string): Promise<void> {
  await write(`${taskPath(board, id)}/open`, 'POST')
}
