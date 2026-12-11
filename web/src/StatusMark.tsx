import type { BoardColumn } from './api.ts'
import { statusStyle } from './cardDisplay.ts'

export default function StatusMark({ name, color = null, dotOnly = false }: {
  name: string
  color?: BoardColumn['color']
  dotOnly?: boolean
}) {
  return (
    <span className="status-mark" title={name} style={statusStyle(color)}>
      <span className="status-dot" aria-hidden="true" />
      <span className={dotOnly ? 'visually-hidden' : 'mark-label'}>{name}</span>
    </span>
  )
}
