import assert from 'node:assert/strict'
import { priorityAppearance } from './priorityColors.ts'
import type { Board } from './api.ts'

const settings = {
  priority_defaults: {
    critical: { color: 'red', animate: true },
    high: { color: 'yellow', animate: true },
    medium: { color: 'blue', animate: false },
    low: { color: 'gray', animate: false },
  },
  priority_colors: { high: '#abcdef' },
  priority_animations: { critical: false, low: true },
} satisfies Pick<Board, 'priority_colors' | 'priority_animations' | 'priority_defaults'>

assert.deepEqual(priorityAppearance('critical', settings), { color: 'red', animate: false })
assert.deepEqual(priorityAppearance('high', settings), { color: '#abcdef', animate: true })
assert.deepEqual(priorityAppearance('medium', settings), { color: 'blue', animate: false })
assert.deepEqual(priorityAppearance('low', settings), { color: 'gray', animate: true })
assert.deepEqual(priorityAppearance('later', settings), { color: 'gray', animate: false })
assert.deepEqual(priorityAppearance('__proto__', settings), { color: 'gray', animate: false })
console.log('6 priority appearance checks passed')
