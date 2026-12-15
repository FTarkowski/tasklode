/// <reference types="node" />

import { readdirSync, readFileSync } from 'node:fs'
import type { BoardColumn, BoardSummary, BoardUser } from './api.ts'
import type { DemoSeed } from './demo/backend.ts'

const showcase = new URL('../../examples/showcase/', import.meta.url)
const read = (path: string) => readFileSync(new URL(path, showcase), 'utf8')

// shortcut: read the showcase's plain scalars and inline string lists, use a YAML parser if the fixtures adopt more syntax.
function fields(source: string) {
  return Object.fromEntries(source.trim().split(/\r?\n/).map((line) => {
    const [, key, value] = /^\s*([\w-]+):\s*(.+)$/.exec(line) ?? []
    if (!key) throw new Error(`Unsupported showcase field: ${line}`)
    return [key, value.startsWith('"') ? JSON.parse(value) as string : value]
  }))
}

function list(value = '[]'): string[] {
  return value.slice(1, -1).split(',').map((item) => item.trim()).filter(Boolean)
    .map((item) => item.startsWith('"') ? JSON.parse(item) : item)
}

export function demoSeed(): DemoSeed {
  const config = read('.tasklode/config.yml')
  function section(name: string) {
    const source = config.match(new RegExp(`^${name}:([^]*?)(?=^\\w|$(?![^]))`, 'm'))?.[1]
    if (source === undefined) throw new Error(`Missing showcase config: ${name}`)
    return source.trim()
  }

  const entries = (source: string) => source.trim().split(/^\s*- /m).filter(Boolean).map(fields)
  const boards = entries(section('boards')) as unknown as BoardSummary[]
  const columns = entries(section('statuses')).map((status): BoardColumn => ({
    id: status.id, name: status.name, color: status.color as BoardColumn['color'],
    description: status.description ?? null, limit: status.limit ? Number(status.limit) : null,
    ...(status.id === 'review' && { review: true }),
  }))
  const users = entries(read('.tasklode/users.yml').replace(/^users:\s*/, '')) as unknown as BoardUser[]
  const blockers: Record<string, string[]> = { 'TL-5': ['TL-2'], 'TL-11': ['TL-5', 'TL-8'], 'TL-10': ['TL-8'] }
  const next: Record<string, string[]> = { 'TL-6': ['TL-12'], 'TL-12': ['TL-9'] }
  const tasks = boards.flatMap(({ id: board, path }) => readdirSync(new URL(path, showcase)).sort().flatMap((file) => {
    if (!file.endsWith('.md')) return []
    const source = /^---\r?\n([^]*?)\r?\n---\r?\n([^]*)$/.exec(read(`${path}/${file}`))
    if (!source) return []
    const data = fields(source[1])
    if (data.type !== 'task') return []
    return [{
      board, path: `${path}/${file}`, id: data.id, title: data.title, status: data.task_status,
      area: data.task_area, assignees: list(data.assignees), priority: data.priority ?? null,
      tags: list(data.tags), due: data.due ?? null, rank: data.rank ?? null,
      created: data.created, updated: data.updated ?? null, updated_by: data.updated_by,
      blocked_by: blockers[data.id] ?? list(data.blocked_by),
      next_steps: next[data.id] ?? list(data.next_steps),
      archived: data.archived === 'true', version: '0', body: source[2],
    }]
  }))
  return {
    boards, columns, users, tasks, idPrefix: section('id_prefix'),
    areas: list(section('areas')), priorities: list(section('priorities')), done: list(section('done_statuses')),
  }
}
