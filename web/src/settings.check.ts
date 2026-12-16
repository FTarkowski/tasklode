/// <reference types="node" />

import assert from 'node:assert/strict'
import { mergePreferences } from './preferences.ts'
import { sections, settingsFromUrl } from './settingsNavigation.ts'

for (const section of sections) {
  assert.equal(settingsFromUrl(new URLSearchParams({ settings: section, card: 'TL-1' })), section)
}
assert.equal(settingsFromUrl(new URLSearchParams('settings=unknown')), null)
assert.equal(settingsFromUrl(new URLSearchParams('card=TL-1')), null)

const base = {
  theme: 'github' as const,
  default_view: { main: 'table' as const },
  hidden_columns: { main: ['todo'], other: ['done'] },
  hidden_fields: { 'table:main': ['updated'] },
  column_widths: { title: 240, tags: 90 },
  board_column_widths: { main: { todo: 400, done: 320 }, other: { todo: 600 } },
  table_sort: { main: 'title', other: '-due' } as const,
  board_sort: { main: 'priority', other: 'manual' } as const,
  board_column_sort: { main: { todo: 'manual', done: '-created' }, other: { todo: 'due' } } as const,
}
const patch = {
  reduce_motion: false,
  default_view: { other: 'board' as const },
  hidden_columns: { main: [] },
  hidden_fields: { 'board:main': ['tags'] },
  column_widths: { tags: 100 },
  board_column_widths: { main: { todo: 500 }, third: { done: 350 } },
  table_sort: { main: null },
  board_sort: { other: '-title' } as const,
  board_column_sort: { main: { todo: null }, third: { done: 'id' } } as const,
}
assert.deepEqual(mergePreferences(base, patch), {
  theme: 'github',
  reduce_motion: false,
  default_view: { main: 'table', other: 'board' },
  hidden_columns: { main: [], other: ['done'] },
  hidden_fields: { 'table:main': ['updated'], 'board:main': ['tags'] },
  column_widths: { title: 240, tags: 100 },
  board_column_widths: { main: { todo: 500, done: 320 }, other: { todo: 600 }, third: { done: 350 } },
  table_sort: { main: null, other: '-due' },
  board_sort: { main: 'priority', other: '-title' },
  board_column_sort: { main: { todo: null, done: '-created' }, other: { todo: 'due' }, third: { done: 'id' } },
})
assert.deepEqual(base.hidden_columns.main, ['todo'])

console.log('10 Settings checks passed')
