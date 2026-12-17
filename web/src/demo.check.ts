/// <reference types="node" />

import assert from 'node:assert/strict'
import type { Board, BoardList, CreatedTask, GitRepositoryStatus, GitStatus, Preferences, TaskDetails } from './api.ts'
import { createDemoBackend } from './demo/backend.ts'
import { demoSeed } from './demoSeed.ts'

const values = new Map<string, string>()
const storage = {
  getItem: (key: string) => values.get(key) ?? null,
  setItem: (key: string, value: string) => values.set(key, value),
}
const seed = demoSeed()
let request = createDemoBackend(seed, storage)
const boardPath = '/api/boards/main'
const read = async <T>(path: string): Promise<T> => (await request(path)).json()
async function write(path: string, method: string, body: object) {
  const result = await request(path, { method, body: JSON.stringify(body) })
  assert.ok(result.ok, await result.clone().text())
  return result
}

const git = await read<GitStatus>('/api/git?board=main')
assert.deepEqual(await read<GitRepositoryStatus[]>('/api/git/repositories'), [{ path: '.', ...git }])

await write('/api/settings/name', 'PATCH', { name: ' North Garden ' })
assert.equal((await read<BoardList>('/api/boards')).project_name, 'North Garden')
await write('/api/settings/name', 'PATCH', { name: '' })
assert.equal((await read<BoardList>('/api/boards')).project_name, 'Showcase')

const initial = await read<Board>(boardPath)
assert.equal(initial.cards.length, 12)
assert.deepEqual(initial.cards.find(({ id }) => id === 'TL-11')?.blocked_by, ['TL-5', 'TL-8'])
assert.ok(initial.cards.find(({ id }) => id === 'TL-2')?.blocks?.includes('TL-5'))

const created: CreatedTask = await (await write(`${boardPath}/tasks`, 'POST', {
  title: 'Draft a sample invoice', status: 'todo', description: 'Draft details.',
})).json()
const taskPath = `${boardPath}/tasks/${created.id}`
await write(`${boardPath}/move`, 'POST', { id: created.id, status: 'in-progress', before: 'TL-6' })
const task = await read<TaskDetails>(taskPath)
await write(`${taskPath}/links`, 'PATCH', {
  version: task.version, change: { kind: 'blocked_by', ids: ['TL-8'], remove: false },
})

request = createDemoBackend(seed, storage)
const board = await read<Board>(boardPath)
const moved = board.cards.find(({ id }) => id === created.id)
assert.equal(moved?.status, 'in-progress')
assert.ok(board.cards.indexOf(moved) < board.cards.findIndex(({ id }) => id === 'TL-6'))
assert.equal(moved?.ready, false)
assert.ok(board.cards.find(({ id }) => id === 'TL-8')?.blocks?.includes(created.id))
const persisted = await read<TaskDetails>(taskPath)
assert.deepEqual(persisted.blocked_by, ['TL-8'])
assert.equal(persisted.body, task.body)

const sourcePath = `${boardPath}/tasks/TL-4`
const source = await read<TaskDetails>(sourcePath)
const updated: TaskDetails = await (await write(`${sourcePath}/notes?as=%40anna`, 'POST', {
  version: source.version, text: 'Ready for review.',
})).json()
assert.ok(updated.body.startsWith(source.body))
assert.ok(updated.body.slice(updated.notes?.content_start, updated.notes?.end).includes('@anna: Ready for review.'))

const { fingerprint } = await read<{ fingerprint: string }>('/api/changes')
const waiting = read<{ fingerprint: string }>(`/api/changes?since=${fingerprint}`)
await write(`${taskPath}/archive`, 'POST', {})
assert.notEqual((await waiting).fingerprint, fingerprint)
assert.ok((await read<TaskDetails[]>(`${boardPath}/archived`)).some(({ id }) => id === created.id))
await write(`${taskPath}/restore`, 'POST', {})
assert.equal((await read<TaskDetails[]>(`${boardPath}/archived`)).length, 0)

const preferencesPath = '/api/me/preferences?user=%40anna'
await write(preferencesPath, 'PUT', { date_format: 'numeric' })
request = createDemoBackend(seed, storage)
assert.equal((await read<Preferences>(preferencesPath)).date_format, 'dmy')
for (const date_format of ['dmy', 'mdy']) {
  await write(preferencesPath, 'PUT', { date_format })
  assert.equal((await read<Preferences>(preferencesPath)).date_format, date_format)
}
await write(preferencesPath, 'PUT', { board_column_widths: { main: { todo: 450, done: 360 } }, board_fit_columns: { main: true, other: true } })
await write(preferencesPath, 'PUT', { board_column_widths: { main: { todo: 520 } }, board_fit_columns: { main: false } })

request = createDemoBackend(seed, storage)
const preferences = await read<Preferences>(preferencesPath)
assert.equal(preferences.date_format, 'mdy')
assert.deepEqual(preferences.board_fit_columns, { main: false, other: true })
assert.deepEqual(preferences.board_column_widths, { main: { todo: 520, done: 360 } })


const demoSettings = await read<{ version: string }>('/api/settings/boards')
await write('/api/settings/boards', 'POST', { id: 'samples', path: 'samples', version: demoSettings.version })
const samples = await read<Board>('/api/boards/samples')
await write('/api/settings/board-override', 'PUT', {
  board: 'samples', version: samples.config_version, group: 'areas', customize: true,
})
await write('/api/areas?board=samples', 'POST', { name: 'Local samples' })
const customized = await read<Board>('/api/boards/samples')
assert.deepEqual(customized.overrides, ['areas'])
assert.deepEqual(customized.areas, [...(initial.areas ?? []), 'Local samples'])
assert.deepEqual((await read<Board>(boardPath)).areas, initial.areas)

await write(preferencesPath, 'PUT', {
  default_view: { samples: 'table' }, table_sort: { samples: 'title' }, hidden_fields: { 'table:samples': ['tags'] },
})
const beforeRename = await read<Board>('/api/boards/samples')
await write('/api/settings/boards', 'PATCH', { id: 'samples', replacement: 'examples', version: beforeRename.config_version })
assert.deepEqual((await read<Board>('/api/boards/examples')).areas, customized.areas)
const renamedPreferences = await read<Preferences>(preferencesPath)
assert.deepEqual(renamedPreferences.default_view, { examples: 'table' })
assert.deepEqual(renamedPreferences.table_sort, { examples: 'title' })
assert.deepEqual(renamedPreferences.hidden_fields, { 'table:examples': ['tags'] })

console.log('Demo backend check passed')
