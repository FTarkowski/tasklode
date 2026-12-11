import type { BoardColumn, Card } from './api.ts'
import { createCardFilter } from './filter.ts'

const columns: BoardColumn[] = [
  { id: 'todo', name: 'To do', color: null, description: null, limit: null },
  { id: 'in-progress', name: 'In progress', color: null, description: null, limit: 2 },
]
const cards: Card[] = [
  {
    id: 'TL-1', area: 'Public Site', title: 'Review backup job', status: 'in-progress', priority: 'High',
    tags: ['needs review', 'infra'], assignees: ['@anna'], due: '2026-12-09', rank: null, updated: null, version: 'a', path: 'TL-1.md',
  },
  {
    id: 'TL-2', title: 'Review navigation', status: 'todo', priority: null,
    tags: ['ui'], assignees: [], due: null, rank: null, updated: null, version: 'a', path: 'TL-2.md',
  },
  {
    id: 'TL-3', title: 'Fix "Retry" button', status: 'todo', priority: 'low',
    tags: ['ui'], assignees: ['@bo'], due: '2026-12-10', rank: null, updated: null, version: 'a', path: 'TL-3.md',
  },
  {
    id: 'TL-4', title: 'Schedule restore drill for TL-3 (#3)', status: 'in-progress', priority: 'low',
    tags: ['infra'], assignees: [], due: '2026-12-11', rank: null, updated: null, version: 'a', path: 'TL-4.md',
  },
]
const cases: [query: string, expected: string[]][] = [
  ['', ['TL-1', 'TL-2', 'TL-3', 'TL-4']],
  ['review', ['TL-1', 'TL-2']],
  ['REVIEW INFRA ANNA tl-1', ['TL-1']],
  ['review bo', []],
  ['area:"public site" #1', ['TL-1']],
  ['public', ['TL-1']],
  ['-area:"public site"', ['TL-2', 'TL-3', 'TL-4']],
  ['"backup job"', ['TL-1']],
  ['"fix \\"retry\\""', ['TL-3']],
  ['tag:"needs review" priority:HIGH', ['TL-1']],
  ['tag:"needs review', ['TL-1']],
  ['tag:ui -assignee:@BO', ['TL-2']],
  ['assignee:Anna assignee:@anna', ['TL-1']],
  ['status:IN-PROGRESS', ['TL-1', 'TL-4']],
  ['status:"In Progress" -due:overdue', ['TL-4']],
  ['due:overdue -tag:ui', ['TL-1']],
  ['due:none', ['TL-2']],
  ['-due:none', ['TL-1', 'TL-3', 'TL-4']],
  ['tag:review', []],
  ['-tag:"needs review"', ['TL-2', 'TL-3', 'TL-4']],
]

const exactIdCards = [...cards, { ...cards[2], id: 'TL-30' }, { ...cards[2], id: 'TEAM-2-3' }]
const exactIdCases: typeof cases = [
  ['#3', ['TL-3', 'TEAM-2-3']],
  ['tL-3', ['TL-3']],
  ['TEAM-2-3', ['TEAM-2-3']],
  ['status:todo #3', ['TL-3', 'TEAM-2-3']],
  ['-#3', ['TL-1', 'TL-2', 'TL-4', 'TL-30']],
  ['"#3"', ['TL-3', 'TL-4', 'TL-30', 'TEAM-2-3']],
  ['#9', []],
]

for (const [fixtures, checks] of [[cards, cases], [exactIdCards, exactIdCases]] as const) {
  for (const [query, expected] of checks) {
    const actual = fixtures.filter(createCardFilter(query, columns, '2026-12-10')).map(({ id }) => id)
    if (actual.join() !== expected.join()) {
      throw new Error('Unexpected results for ' + JSON.stringify(query) + '. Expected [' + expected + '], got [' + actual + '].')
    }
  }
}

console.log('Filter checks passed (' + (cases.length + exactIdCases.length) + ' cases).')
