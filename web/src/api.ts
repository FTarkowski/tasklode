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
}

export interface StatusPatch {
  name?: string
  color?: string | null
  description?: string | null
}

export interface Board extends BoardSummary {
  columns: BoardColumn[]
  cards: Card[]
  invalid: InvalidFile[]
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

export async function updateStatus(id: string, patch: StatusPatch): Promise<void> {
  await request(`/api/statuses/${encodeURIComponent(id)}`, {
    method: 'PATCH',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(patch),
  })
}
