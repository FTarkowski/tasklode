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

export interface Board extends BoardSummary {
  columns: string[]
  cards: Card[]
  invalid: InvalidFile[]
}

async function getJson<T>(path: string, signal?: AbortSignal): Promise<T> {
  const response = await fetch(path, { signal, cache: 'no-store' })

  if (!response.ok) {
    const message = (await response.text()).trim()
    throw new Error(message || `Request failed (HTTP ${response.status}).`)
  }

  return response.json()
}

export function getBoards(signal?: AbortSignal): Promise<BoardSummary[]> {
  return getJson('/api/boards', signal)
}

export function getBoard(id: string, signal?: AbortSignal): Promise<Board> {
  return getJson(`/api/boards/${encodeURIComponent(id)}`, signal)
}
