import type { BoardSummary } from './api.ts'

export function selectBoard(boards: BoardSummary[], urlBoard: string | null, homeBoard?: string | null) {
  const requested = urlBoard ?? homeBoard
  return boards.find(({ id }) => id === requested) ?? boards[0]
}
