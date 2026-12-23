import type { TaskDetails } from './api.ts'
import { bodyPatch, cardUrl, editDraft, fieldPatch, opensCard, withUrlParam } from './cardPanel.ts'

function equal(actual: unknown, expected: unknown) {
  if (JSON.stringify(actual) !== JSON.stringify(expected)) {
    throw new Error(`Expected ${JSON.stringify(expected)}, got ${JSON.stringify(actual)}.`)
  }
}

const url = 'http://localhost:4280/?q=tag%3Aui&board=main&view=table&sort=-due#board'
equal(cardUrl('http://localhost:4280/?q=tag%3Aui', 'main', 'TL-3').search, '?q=tag%3Aui&card=TL-3&board=main')
equal(cardUrl(url, 'notes', 'TL-3').searchParams.get('board'), 'notes')
const opened = withUrlParam(url, 'card', 'TL-3')
equal(opened.searchParams.get('card'), 'TL-3')
equal(opened.searchParams.get('q'), 'tag:ui')
equal(opened.searchParams.get('view'), 'table')
equal(opened.searchParams.get('sort'), '-due')
equal(withUrlParam(opened.href, 'card', null).href, url)
const boardView = withUrlParam(opened.href, 'view', null)
equal(boardView.search, '?q=tag%3Aui&board=main&sort=-due&card=TL-3')
const boardOrder = withUrlParam(opened.href, 'sort', null)
equal(boardOrder.search, '?q=tag%3Aui&board=main&view=table&card=TL-3')

const task: TaskDetails = {
  id: 'TL-3', path: 'TL-3.md', version: '123abc', title: 'Fix nav', status: 'todo',
  assignees: ['@anna'], tags: [], due: '2026-12-10', priority: null, rank: null,
  created: '2026-12-09', updated: null, body: '\r\nLine\r\n',
}
equal(fieldPatch(task, 'assignees', ['@anna']), undefined)
equal(fieldPatch(task, 'title', task.title), undefined)
equal(fieldPatch(task, 'assignees', []), { version: task.version, fields: { assignees: [] } })
equal(fieldPatch(task, 'due', null), { version: task.version, fields: { due: null } })
equal(bodyPatch(task, '\nLine\n'), undefined)
equal(fieldPatch(task, 'start', null), { version: task.version, fields: { start: null } })
const moves = [{ at: '2027-01-02T10:00Z', from: 'todo', to: 'doing' }]
equal(fieldPatch(task, 'scheduled_moves', moves), { version: task.version, fields: { scheduled_moves: moves } })
equal(fieldPatch({ ...task, scheduled_moves: moves }, 'scheduled_moves', []), { version: task.version, fields: { scheduled_moves: [] } })
equal(bodyPatch(task, ''), { version: task.version, body: '' })
equal(opensCard(0, '', false, false), true)
equal(opensCard(1, 'touch', false, false), true)
equal(opensCard(1, '', true, false), true)
equal(opensCard(1, 'mouse', true, true), false)
equal(opensCard(2, 'mouse', false, true), true)
equal(opensCard(2, 'mouse', false, false), false)
equal(opensCard(1, 'mouse', false, false, 'double_click'), false)
equal(opensCard(1, 'mouse', true, false, 'single_click'), true)
equal(opensCard(2, 'mouse', false, false, 'single_click'), true)
equal(opensCard(1, 'pen', false, false, 'single_click'), true)
equal(opensCard(0, 'mouse', false, false, 'single_click'), true)
equal(opensCard(1, 'touch', false, false, 'single_click'), true)
equal(opensCard(1, '', true, false, 'single_click'), true)

const draft = editDraft(task, null, 'body', 'Local edit')
const external = { ...task, body: 'External edit', version: '789def' }
equal(editDraft(external, draft, 'title', 'Local title'), { base: task, body: 'Local edit', title: 'Local title' })
equal(draft && bodyPatch(draft.base, draft.body ?? ''), { version: task.version, body: 'Local edit' })
equal(editDraft(external, draft, 'body', '\nLine\n'), null)

console.log('Card panel checks passed (34 assertions).')
