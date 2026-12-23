import type { BoardColumn, Card } from './api.ts'
import { withUrlParam } from './cardPanel.ts'
import { createCardFilter } from './filter.ts'

const columns: BoardColumn[] = [
  { id: 'todo', name: 'To do', color: null, description: null, limit: null },
  { id: 'in-progress', name: 'In progress', color: null, description: null, limit: 2 },
]
const cards: Card[] = [
  {
    id: 'TL-1', area: 'Public Site', start: '2026-12-09T14:00+02:00', title: 'Review backup job', status: 'in-progress', priority: 'High',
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
  ['start:2026-12-09', ['TL-1']],
  ['-start:none', ['TL-1']],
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

const rangeCards: Card[] = [
  ...Array.from({ length: 46 }, (_, index) => {
    const number = 294 + index
    return {
      ...cards[1],
      id: 'TL-' + number,
      area: 'Platform',
      title: 'Release notes',
      tags: number === 301 || number === 320 ? ['0.0.13'] : ['x'],
    }
  }),
  { ...cards[1], id: 'OPS-300' },
  { ...cards[1], id: 'TL-1300', title: 'Version 300', area: 'Platform' },
  { ...cards[1], id: 'TL-9007199254740993' },
  { ...cards[1], id: 'TL-9007199254740994' },
]
const rangeIds = rangeCards.slice(6, 42).map(({ id }) => id)
const sharedUrl = withUrlParam('https://example.test/?view=table', 'q', '#300-301, TL-320')
const rangeCases: typeof cases = [
  ['TL-300-TL-335', rangeIds],
  ['TL-300-335', rangeIds],
  ['tl-335-Tl-300', rangeIds],
  ['TL-335-300', rangeIds],
  ['300-335', [...rangeIds, 'OPS-300']],
  ['#300-335', [...rangeIds, 'OPS-300']],
  ['#335-300', [...rangeIds, 'OPS-300']],
  ['TL-300, TL-335', ['TL-300', 'TL-335']],
  ['TL-300 TL-335', ['TL-300', 'TL-335']],
  ['TL-300 , TL-335', ['TL-300', 'TL-335']],
  ['#300 #335', ['TL-300', 'TL-335', 'OPS-300']],
  ['TL-300-305, TL-320', [...rangeIds.slice(0, 6), 'TL-320']],
  ['TL-300', ['TL-300']],
  ['#300', ['TL-300', 'OPS-300']],
  ['300', ['TL-300', 'OPS-300']],
  ['300 335', ['TL-300', 'TL-335', 'OPS-300']],
  ['version 300', ['TL-1300']],
  ['area:platform #300', ['TL-300']],
  ['id:300-335', [...rangeIds, 'OPS-300']],
  ['id:TL-300,TL-301', ['TL-300', 'TL-301']],
  ['id:TL-300, TL-301', ['TL-300', 'TL-301']],
  ['TL-300-335 tag:0.0.13', ['TL-301', 'TL-320']],
  ['TL-300-335 -tag:x "release notes"', ['TL-301', 'TL-320']],
  ['TL-300-302 -TL-300', ['TL-301', 'TL-302']],
  ['TL-300 TL-301 -id:300', ['TL-301']],
  ['9007199254740993-9007199254740993', ['TL-9007199254740993']],
  [sharedUrl.searchParams.get('q') ?? '', ['TL-300', 'TL-301', 'TL-320', 'OPS-300']],
]

for (const [fixtures, checks] of [[cards, cases], [exactIdCards, exactIdCases], [rangeCards, rangeCases]] as const) {
  for (const [query, expected] of checks) {
    const actual = fixtures.filter(createCardFilter(query, columns, '2026-12-10')).map(({ id }) => id)
    if (actual.join() !== expected.join()) {
      throw new Error('Unexpected results for ' + JSON.stringify(query) + '. Expected [' + expected + '], got [' + actual + '].')
    }
  }
}

console.log('Filter checks passed (' + (cases.length + exactIdCases.length + rangeCases.length) + ' cases).')
