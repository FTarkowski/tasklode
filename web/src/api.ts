export interface BoardSummary {
  id: string
}

export interface Card {
  path: string
  id: string
  title: string
  status: string
  assignees: string[]
  priority: string | null
  tags: string[]
  due: string | null
  rank: string | null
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
}

export interface NewTask {
  title: string
  status: string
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
  invalid: InvalidFile[]
  priorities: string[]
  users: BoardUser[]
}

async function request(path: string, options: RequestInit): Promise<Response> {
  const response = await fetch(path, options)

  if (!response.ok) {
    const message = (await response.text()).trim()
    throw new Error(message || `Request failed (HTTP ${response.status}).`)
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

export function getBoard(id: string, signal?: AbortSignal): Promise<Board> {
  return getJson(`/api/boards/${encodeURIComponent(id)}`, signal)
}

function write(path: string, method: 'PATCH' | 'POST' | 'DELETE', body?: object): Promise<Response> {
  return request(path, {
    method,
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(body),
  })
}

export async function updateStatus(id: string, patch: StatusPatch): Promise<void> {
  await write(`/api/statuses/${encodeURIComponent(id)}`, 'PATCH', patch)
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
