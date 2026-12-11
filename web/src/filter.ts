import type { BoardColumn, Card } from './api.ts'
import { taskNumber } from './cardDisplay.ts'

export function createCardFilter(query: string, columns: readonly BoardColumn[], today: string) {
  const columnNames = new Map(columns.map(({ id, name }) => [id, name.toLowerCase()]))
  const terms = Array.from(query.toLowerCase().matchAll(/(?:[^\s"]|"(?:[^"\\]|\\.)*(?:"|$))+/g), ([token]) => {
    const negated = token.startsWith('-') && token.length > 1
    const term = negated ? token.slice(1) : token
    const field = /^(tag|assignee|priority|status|area|due):/.exec(term)
    const value = (field ? term.slice(field[0].length) : term)
      .replace(/"((?:[^"\\]|\\.)*)(?:"|$)/g, (_, quoted: string) => quoted.replace(/\\(["\\])/g, '$1'))
    const id = /^(?:#|[^"\s]+-)\d+$/.test(term)
    return { negated, field: field?.[1] ?? (id ? 'id' : undefined), value }
  }).filter(({ value }) => value !== '')

  function matches(card: Card, field: string | undefined, value: string): boolean {
    switch (field) {
      case 'id':
        return card.id.toLowerCase() === value || taskNumber(card.id) === value
      case 'tag':
        return card.tags.some((tag) => tag.toLowerCase() === value)
      case 'assignee':
        return card.assignees.some((id) => id.toLowerCase().replace(/^@/, '') === value.replace(/^@/, ''))
      case 'priority':
        return card.priority?.toLowerCase() === value
      case 'area':
        return card.area?.toLowerCase() === value
      case 'status':
        return card.status.toLowerCase() === value || columnNames.get(card.status) === value
      case 'due':
        return value === 'overdue' ? card.due !== null && card.due < today : value === 'none' && card.due === null
      default:
        return [card.id, taskNumber(card.id), card.title, card.area ?? '', ...card.tags, ...card.assignees].some((text) => text.toLowerCase().includes(value))
    }
  }

  return (card: Card) => terms.every(({ negated, field, value }) => matches(card, field, value) !== negated)
}
