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
}
const patch = {
  reduce_motion: false,
  default_view: { other: 'board' as const },
  hidden_columns: { main: [] },
  hidden_fields: { 'board:main': ['tags'] },
}
assert.deepEqual(mergePreferences(base, patch), {
  theme: 'github',
  reduce_motion: false,
  default_view: { main: 'table', other: 'board' },
  hidden_columns: { main: [], other: ['done'] },
  hidden_fields: { 'table:main': ['updated'], 'board:main': ['tags'] },
})
assert.deepEqual(base.hidden_columns.main, ['todo'])

console.log('10 Settings checks passed')
