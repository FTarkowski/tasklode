import type { BoardColumn, Card } from './api.ts'
import { taskNumber } from './cardDisplay.ts'

type IdMatch = { exact: string } | { prefix?: string; start: bigint; end: bigint; legacyId?: string }

function parseId(value: string): IdMatch | undefined {
  const repeated = /^([^#,"\s]+)-(\d+)-\1-(\d+)$/.exec(value)
  const range = repeated ?? /^(?:([^#,"\s]+)-|#)?(\d+)-(\d+)$/.exec(value)
  if (range) {
    const [, prefix, first, last] = range
    const left = BigInt(first)
    const right = BigInt(last)
    const [start, end] = left <= right ? [left, right] : [right, left]
    // A shortened range can also be the literal ID of a task with a legacy hyphenated prefix.
    return { prefix, start, end, legacyId: !repeated && prefix ? value : undefined }
  }
  const single = /^(?:([^#,"\s]+)-|#)?(\d+)$/.exec(value)
  if (!single) return
  if (single[1]) return { exact: value }
  const number = BigInt(single[2])
  return { start: number, end: number }
}

export function createCardFilter(query: string, columns: readonly BoardColumn[], today: string) {
  const columnNames = new Map(columns.map(({ id, name }) => [id, name.toLowerCase()]))
  const terms = Array.from(query.toLowerCase().matchAll(/(?:[^\s"]|"(?:[^"\\]|\\.)*(?:"|$))+/g), ([token]) => {
    const negated = token.startsWith('-') && token.length > 1
    const term = negated ? token.slice(1) : token
    const field = /^(id|tag|assignee|priority|status|area|due|start):/.exec(term)?.[1]
    const value = (field ? term.slice(field.length + 1) : term)
      .replace(/"((?:[^"\\]|\\.)*)(?:"|$)/g, (_, quoted: string) => quoted.replace(/\\(["\\])/g, '$1'))
    const ids = field === 'id' || (!field && !term.includes('"'))
      ? value.split(',').filter(Boolean).map(parseId)
      : []
    return { negated, field, value, ids: ids.length && ids.every((id) => id !== undefined) ? ids : undefined }
  }).filter(({ value }) => value !== '')

  const hasText = terms.some(({ field, value, ids }) => !field && !ids && !/^,+$/.test(value))
  const includeIds: IdMatch[] = []
  const excludeIds: IdMatch[] = []
  const otherTerms = terms.filter(({ negated, field, value, ids }, index) => {
    if (!field && /^,+$/.test(value) && terms[index - 1]?.ids && terms[index + 1]?.ids) return false
    if (!ids || (!field && hasText && /^\d+$/.test(value))) return true
    const target = negated ? excludeIds : includeIds
    for (const id of ids) target.push(id)
    return false
  })

  function matches(card: Card, field: string | undefined, value: string): boolean {
    switch (field) {
      case 'id':
        return false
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
      case 'start':
        return value === 'none' ? !card.start : card.start?.slice(0, 10) === value
      case 'due':
        return value === 'overdue' ? card.due !== null && card.due < today : value === 'none' && card.due === null
      default:
        return [card.id, taskNumber(card.id), card.title, card.area ?? '', ...card.tags, ...card.assignees].some((text) => text.toLowerCase().includes(value))
    }
  }

  return (card: Card) => {
    if (!otherTerms.every(({ negated, field, value }) => matches(card, field, value) !== negated)) return false
    if (!includeIds.length && !excludeIds.length) return true

    const id = card.id.toLowerCase()
    const parts = /^(?:(.+)-)?(\d+)$/.exec(id)
    const number = parts ? BigInt(parts[2]) : undefined
    const matchesId = (match: IdMatch) => {
      if ('exact' in match) return id === match.exact
      return id === match.legacyId || (number !== undefined
        && (!match.prefix || match.prefix === parts?.[1]) && number >= match.start && number <= match.end)
    }

    return (!includeIds.length || includeIds.some(matchesId)) && !excludeIds.some(matchesId)
  }
}
