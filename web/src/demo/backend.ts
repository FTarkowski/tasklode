import type {
  AgentQueue, Board, BoardColumn, BoardSummary, BoardUser, Card, CardMove, GitStatus,
  LinkChange, NewTask, Preferences, TaskDetails, TaskPatch,
} from '../api.ts'
import { sectionRange } from '../handoff.ts'
import { parseDateFormat } from '../cardDisplay.ts'
import { mergePreferences, renamePreferenceKey } from '../preferences.ts'

type DemoTask = Omit<TaskDetails, 'notes'> & {
  board: string
  archived: boolean
  blocked_by: string[]
  next_steps: string[]
}
type DemoOptions = Pick<DemoSeed, 'areas' | 'columns' | 'done' | 'priorities'> & {
  queue: AgentQueue
  appearance: Record<string, Partial<Appearance>>
}
type Appearance = { color: NonNullable<BoardColumn['color']>; animate: boolean }

export interface DemoSeed {
  boards: BoardSummary[]
  columns: BoardColumn[]
  users: BoardUser[]
  tasks: DemoTask[]
  idPrefix: string
  areas: string[]
  priorities: string[]
  done: string[]
}

const storageKey = 'tasklode-demo-state'
const priorityDefaults: Record<string, Appearance> = {
  critical: { color: 'red', animate: true },
  high: { color: 'yellow', animate: true },
  medium: { color: 'blue', animate: false },
  low: { color: 'gray', animate: false },
}
const about = { version: 'demo', path: 'Showcase', read_only: false }
const git: GitStatus = {
  branch: 'demo', ahead: 0, behind: 0, dirty: [], repository_wide: false, task_ids: {}, id_prefix: null, last_commit: null,
}
const empty = () => new Response(null, { status: 204 })
const error = (status: number, message: string) => new Response(message, { status })
const number = (id: string) => Number(id.split('-').at(-1))
const date = () => new Date().toISOString().slice(0, 10)

function reorder<T>(items: T[], index: number, direction: string) {
  const target = index + (direction === 'left' ? -1 : 1)
  if (index >= 0 && target >= 0 && target < items.length) items.splice(target, 0, ...items.splice(index, 1))
}

export function createDemoBackend(seed: DemoSeed, storage?: Pick<Storage, 'getItem' | 'setItem'>) {
  const initial = {
    ...structuredClone(seed),
    revision: 0,
    projectName: '',
    defaultBoard: seed.boards[0].id,
    preferences: {} as Record<string, Preferences>,
    boardOptions: {} as Record<string, Partial<DemoOptions>>,
    appearance: {} as Record<string, Partial<Appearance>>,
    queue: { respect_blocked_by: true, columns: null, status: null } as AgentQueue,
  }
  const changes = new EventTarget()
  let state = initial
  try {
    const saved = storage?.getItem(storageKey)
    if (saved) state = { ...initial, ...JSON.parse(saved) }
  } catch {
    // The demo can run in memory when storage is unavailable.
  }

  function scope(board: string | null, key: keyof DemoOptions) {
    const options = board && Object.hasOwn(state.boardOptions, board) ? state.boardOptions[board] : undefined
    return options && Object.hasOwn(options, key) ? options : state
  }

  function scopedTasks(board: string | null, key: keyof DemoOptions) {
    const options = scope(board, key)
    return state.tasks.filter((task) => scope(task.board, key) === options)
  }

  function save() {
    state.revision++
    changes.dispatchEvent(new Event('write'))
    try {
      storage?.setItem(storageKey, JSON.stringify(state))
    } catch {
      // Keep the current session usable.
    }
  }

  function touch(task: DemoTask, actor: string | null) {
    task.version = String(state.revision + 1)
    task.updated = new Date().toISOString()
    if (actor) task.updated_by = actor
  }

  function card(task: DemoTask): Card {
    const { board: _board, body: _body, archived: _archived, ...fields } = task
    return {
      ...fields,
      blocks: state.tasks.filter((item) => item.blocked_by.includes(task.id)).map((item) => item.id),
      previous_steps: state.tasks.filter((item) => item.next_steps.includes(task.id)).map((item) => item.id),
      ready: task.blocked_by.every((id) => state.tasks.some((item) => item.id === id && scope(item.board, 'done').done!.includes(item.status))),
      ...(sectionRange(task.body, 'Handoff') && { has_handoff: true }),
    }
  }

  function details(task: DemoTask): TaskDetails {
    return { ...card(task), created: task.created, body: task.body, notes: sectionRange(task.body, 'Notes') }
  }

  function cards(board: string, archived = false) {
    return state.tasks.filter((task) => task.board === board && task.archived === archived).sort((a, b) =>
      (a.rank ?? '~').localeCompare(b.rank ?? '~') || number(a.id) - number(b.id),
    )
  }

  function create(board: BoardSummary, input: Omit<NewTask, 'area' | 'priority' | 'due'> & Partial<Pick<Card, 'area' | 'priority' | 'due'>>, actor: string | null, source?: DemoTask) {
    const id = `${state.idPrefix}-${Math.max(0, ...state.tasks.map((task) => number(task.id))) + 1}`
    const task: DemoTask = {
      id, board: board.id, path: `${board.path}/${id}.md`, title: input.title, status: input.status,
      area: input.area, priority: input.priority ?? null, assignees: input.assignees ?? [],
      tags: input.tags ?? [], due: input.due ?? null, rank: null, archived: false,
      blocked_by: [...source?.blocked_by ?? []], next_steps: [...source?.next_steps ?? []], created: date(), updated: null, version: String(state.revision + 1),
      body: source?.body ?? (input.description ? `\n## Description\n\n${input.description}\n` : ''),
      updated_by: actor ?? undefined,
    }
    state.tasks.push(task)
    return { id, path: task.path }
  }

  function move(board: string, input: CardMove, actor: string | null) {
    const task = state.tasks.find((item) => item.board === board && item.id === input.id && !item.archived)
    if (!task) return error(404, 'Task not found')
    const destination = cards(board).filter((item) => item.status === input.status && item !== task)
    const index = destination.findIndex((item) => item.id === input.before)
    destination.splice(index < 0 ? destination.length : index, 0, task)
    task.status = input.status
    // shortcut: rerank the demo column, use fractional ranks if preserving each neighbour's revision matters.
    destination.forEach((item, position) => {
      const rank = (position + 1).toString(36).padStart(6, '0')
      if (item.rank !== rank || item === task) {
        item.rank = rank
        touch(item, actor)
      }
    })
    return empty()
  }

  function taskRequest(board: BoardSummary, id: string, action: string, method: string, body: string, actor: string | null) {
    const task = state.tasks.find((item) => item.board === board.id && item.id === id)
    if (!task) return error(404, 'Task not found')
    if (method === 'GET') return Response.json(details(task))
    if (action === 'open') return empty()
    if (action === 'copy') {
      const { status } = JSON.parse(body)
      const titles = new Set(cards(board.id).filter((item) => item.status === status).map((item) => item.title))
      let title = `${task.title} - Copy`
      for (let count = 2; titles.has(title); count++) title = `${task.title} - Copy (${count})`
      return Response.json(create(board, { ...task, status, title }, actor, task))
    }
    if (action === 'archive' || action === 'restore') {
      task.archived = action === 'archive'
      touch(task, actor)
      return empty()
    }

    const input = JSON.parse(body) as TaskPatch & { change: LinkChange; text: string }
    if (input.version !== task.version) return error(409, 'Task changed. Reopen it and try again.')
    if (action === 'links') {
      const { kind, ids, remove } = input.change
      const previous = task[kind]
      if (!remove && ids.some((id) => id === task.id || !state.tasks.some((item) => item.id === id))) {
        return error(422, 'Invalid task link')
      }
      task[kind] = remove ? previous.filter((id) => !ids.includes(id)) : [...new Set([...previous, ...ids])]
      const taskId = task.id
      const predecessors = (id: string) => [
        ...state.tasks.find((item) => item.id === id)?.blocked_by ?? [],
        ...state.tasks.filter((item) => item.next_steps.includes(id)).map((item) => item.id),
      ]
      const seen = new Set<string>()
      function reachesTask(id: string): boolean {
        if (id === taskId) return true
        if (seen.has(id)) return false
        seen.add(id)
        return predecessors(id).some(reachesTask)
      }
      // A new cycle must return to the edited task.
      if (!remove && predecessors(taskId).some(reachesTask)) {
        task[kind] = previous
        return error(422, 'Task links would create a cycle')
      }
    } else if (action === 'notes') {
      const notes = sectionRange(task.body, 'Notes')
      const eol = task.body.includes('\r\n') ? '\r\n' : '\n'
      const entry = `- ${date()} ${actor ?? '@visitor'}: ${input.text.trim()}${eol}`
      if (notes) {
        const content = task.body.slice(notes.content_start, notes.end)
        const lastLine = content.trimEnd()
        const end = notes.content_start + lastLine.length + (content.slice(lastLine.length).match(/^[ \t]*\r?\n/)?.[0].length ?? 0)
        const head = task.body.slice(0, end)
        const newline = head.endsWith('\n') ? '' : eol
        task.body = `${head}${newline}${lastLine ? '' : eol}${entry}${task.body.slice(end)}`
      } else {
        const newline = !task.body || task.body.endsWith('\n') ? '' : eol
        task.body += `${newline}${eol}## Notes${eol}${eol}${entry}`
      }
    } else {
      Object.assign(task, input.fields)
      if (input.body !== undefined) task.body = input.body
    }
    touch(task, actor)
    return action === 'links' ? empty() : Response.json(details(task))
  }

  function boardRequest(id: string, route: string[], method: string, body: string, actor: string | null) {
    if (!id) return Response.json({
      boards: state.boards.map((board) => ({
        ...board,
        open_count: state.tasks.filter((task) =>
          task.board === board.id && !task.archived && !scope(task.board, 'done').done!.includes(task.status)).length,
      })),
      project_name: state.projectName || 'Showcase',
      configured_name: state.projectName || null,
      folder_name: 'Showcase',
      read_only: false,
    })
    const board = state.boards.find((item) => item.id === id)
    if (!board) return error(404, 'Board not found')
    const [resource, item, action] = route
    if (resource === 'archived') return Response.json(cards(id, true).map(card))
    if (resource === 'move') return move(id, JSON.parse(body), actor)
    if (resource === 'columns' && action === 'archive') {
      const tasks = cards(id).filter((task) => task.status === item)
      for (const task of tasks) {
        task.archived = true
        touch(task, actor)
      }
      return Response.json({ archived: tasks.length })
    }
    if (resource === 'tasks') {
      return item ? taskRequest(board, item, action, method, body, actor)
        : Response.json(create(board, JSON.parse(body), actor), { status: 201 })
    }
    const appearances = Object.entries(scope(id, 'appearance').appearance!)
    const overrides = Object.hasOwn(state.boardOptions, id) ? state.boardOptions[id] : {}
    const columns = scope(id, 'columns').columns!
    const queue = scope(id, 'queue').queue!
    const statusExists = (id: string) => columns.some((column) => column.id === id)
    const snapshot: Board = {
      ...board, read_only: false, columns,
      agent_queue: { ...queue, columns: queue.columns?.filter(statusExists) ?? null,
        status: queue.status !== null && statusExists(queue.status) ? queue.status : null },
      overrides: Object.keys(overrides).flatMap((key) => ({
        columns: ['statuses'], done: ['done_statuses'], queue: ['next'],
        areas: ['areas'], priorities: ['priorities'], appearance: [],
      }[key] ?? [])),
      done_statuses: scope(id, 'done').done!,
      config_version: String(state.revision), cards: cards(id).map(card),
      archived_count: cards(id, true).length, invalid: [], link_problems: [],
      link_tasks: state.tasks.map(({ id, title, version, board, archived }) => ({ id, title, version, board, archived })),
      id_prefix: state.idPrefix, priorities: scope(id, 'priorities').priorities!, priority_defaults: priorityDefaults,
      priority_colors: Object.fromEntries(appearances.flatMap(([name, value]) => value.color ? [[name, value.color]] : [])),
      priority_animations: Object.fromEntries(appearances.flatMap(([name, value]) => value.animate == null ? [] : [[name, value.animate]])),
      areas: scope(id, 'areas').areas!, users: state.users,
      fields: { title: 'title', status: 'task_status', area: 'task_area', assignees: 'assignees',
        priority: 'priority', tags: 'tags', due: 'due', created: 'created' },
    }
    return Response.json(snapshot)
  }

  function settingsRequest(resource: string, method: string, body: string, boardId: string | null) {
    if (resource === 'board-import') return new Response('File import is unavailable in the demo.', { status: 403 })
    if (resource === 'boards' && method === 'GET') {
      return Response.json({
        version: String(state.revision), read_only: false, default_board: state.defaultBoard,
        boards: state.boards.map((board) => ({
          ...board, task_count: state.tasks.filter((task) => task.board === board.id).length,
        })),
      })
    }
    const { id, path, replacement, version, ...input } = JSON.parse(body) as
      { id: string; path?: string; replacement?: string; version?: string; id_prefix: string; name: string } & AgentQueue
    if (version !== undefined && version !== String(state.revision)) return error(409, 'Settings changed')
    if (resource === 'name') state.projectName = input.name.trim()
    if (resource === 'id-prefix') state.idPrefix = input.id_prefix
    if (resource === 'agent-queue') {
      const { columns, status, respect_blocked_by } = input
      scope(boardId, 'queue').queue = { columns, status, respect_blocked_by }
    }
    if (resource === 'board-override') {
      const { board, group, customize } = JSON.parse(body)
      const groups: Record<string, (keyof DemoOptions)[]> = {
        areas: ['areas'], columns: ['columns', 'done'], priorities: ['priorities', 'appearance'], agent_queue: ['queue'],
      }
      if (!state.boards.some(({ id }) => id === board) || !Object.hasOwn(groups, group)) return error(404, 'Unknown board or settings group')
      const options = Object.hasOwn(state.boardOptions, board) ? state.boardOptions[board] : {}
      const values = groups[group].map((key) => [key, structuredClone(scope(board, key)[key])])
      if (customize) Object.assign(options, Object.fromEntries(values))
      else for (const key of groups[group]) delete options[key]
      state.boardOptions = { ...state.boardOptions, [board]: options }
    }
    if (resource === 'boards') {
      const board = state.boards.find((item) => item.id === id)
      const tasks = state.tasks.filter((task) => task.board === id)
      if (method === 'POST') {
        if (board) return error(409, 'Board already exists')
        if (!path) return error(422, 'Board folder is required')
        state.boards.push({ id, path })
      } else if (!board) {
        return error(404, 'Board not found')
      } else if (method === 'DELETE') {
        if (tasks.length || state.boards.length === 1) return error(409, 'Board cannot be removed')
        state.boards = state.boards.filter((item) => item !== board)
        delete state.boardOptions[id]
        if (state.defaultBoard === id) state.defaultBoard = state.boards[0].id
      } else if (replacement) {
        if (state.boards.some((item) => item !== board && item.id === replacement)) return error(409, 'Board already exists')
        board.id = replacement
        if (Object.hasOwn(state.boardOptions, id)) {
          state.boardOptions = { ...state.boardOptions, [replacement]: state.boardOptions[id] }
          delete state.boardOptions[id]
        }
        for (const prefs of Object.values(state.preferences)) {
          for (const key of ['default_view', 'hidden_columns', 'table_sort', 'board_sort',
            'board_column_sort', 'board_column_widths', 'board_fit_columns'] as const) {
            renamePreferenceKey(prefs[key], id, replacement)
          }
          for (const view of ['board', 'table']) {
            renamePreferenceKey(prefs.hidden_fields, `${view}:${id}`, `${view}:${replacement}`)
          }
          if (prefs.home_board === id) prefs.home_board = replacement
        }
        for (const task of tasks) task.board = replacement
        if (state.defaultBoard === id) state.defaultBoard = replacement
      } else if (path) {
        board.path = path
        for (const task of tasks) task.path = `${path}/${task.path.split('/').at(-1)}`
      }
    }
    return empty()
  }

  function statusRequest(id: string, action: string, method: string, body: string, board: string | null) {
    const columns = scope(board, 'columns').columns!
    const tasks = scopedTasks(board, 'columns')
    const queueUsesStatus = state.boards.some(({ id: boardId }) => {
      if (scope(boardId, 'columns').columns !== columns) return false
      const queue = scope(boardId, 'queue').queue!
      return queue.columns?.includes(id) || queue.status === id
    })
    const index = columns.findIndex((column) => column.id === id)
    if (method === 'DELETE') {
      if ((columns.length === 1 && columns === state.columns) || tasks.some((task) => task.status === id) || queueUsesStatus) return error(409, 'Status is in use')
      if (index >= 0) columns.splice(index, 1)
    } else {
      const patch = JSON.parse(body)
      if (action === 'move') reorder(columns, index, patch.direction)
      else if (id && index >= 0) Object.assign(columns[index], patch)
      else if (id) return error(404, 'Status not found')
      else {
        if (columns.some((column) => column.id === patch.id)) return error(409, 'Status already exists')
        columns.push({ name: patch.id, color: null, description: null, limit: null, ...patch })
      }
    }
    return empty()
  }

  function priorityRequest(id: string, action: string, method: string, body: string, board: string | null) {
    const priorities = scope(board, 'priorities').priorities!
    const options = scope(board, 'appearance')
    const appearanceOverrides = options.appearance!
    const tasks = scopedTasks(board, 'priorities')
    const index = priorities.indexOf(id)
    if (method === 'DELETE') {
      if (index >= 0) priorities.splice(index, 1)
      delete appearanceOverrides[id]
      for (const task of tasks.filter((item) => item.priority === id)) {
        task.priority = null
        touch(task, null)
      }
    } else {
      const { name, color, animate, direction } = JSON.parse(body)
      if (action === 'move') reorder(priorities, index, direction)
      else {
        if (name !== id && priorities.includes(name)) return error(409, 'Priority already exists')
        if (index < 0) priorities.push(name)
        else priorities[index] = name
        const appearance = { ...(Object.hasOwn(appearanceOverrides, id) ? appearanceOverrides[id] : undefined) }
        if (color === null) delete appearance.color
        else if (color !== undefined) appearance.color = color
        if (animate === null) delete appearance.animate
        else if (animate !== undefined) appearance.animate = animate
        delete appearanceOverrides[id]
        options.appearance = { ...appearanceOverrides, [name]: appearance }
        if (id && id !== name) {
          for (const task of tasks.filter((item) => item.priority === id)) {
            task.priority = name
            touch(task, null)
          }
        }
      }
    }
    return empty()
  }

  function userRequest(id: string, method: string, body: string, clear: boolean) {
    if (id === 'import') return method === 'GET' ? Response.json([]) : empty()
    const assigned = (id: string) => state.tasks.filter((task) => task.assignees.includes(id))
    if (method === 'GET') return Response.json(state.users.map((user) => ({ ...user, task_count: assigned(user.id).length })))

    const user = state.users.find((item) => item.id === id)
    if (method === 'DELETE') {
      const tasks = assigned(id)
      if (tasks.length && !clear) return error(409, 'Member is assigned to tasks')
      state.users = state.users.filter((item) => item !== user)
      for (const task of tasks) {
        task.assignees = task.assignees.filter((assignee) => assignee !== id)
        touch(task, null)
      }
    } else {
      const patch = JSON.parse(body) as BoardUser
      if (patch.id && patch.id !== id && state.users.some((item) => item.id === patch.id)) {
        return error(409, 'Member already exists')
      }
      if (!id) state.users.push(patch)
      else if (!user) return error(404, 'Member not found')
      else {
        Object.assign(user, patch)
        if (patch.id && patch.id !== id) {
          for (const task of assigned(id)) {
            task.assignees = task.assignees.map((assignee) => assignee === id ? patch.id : assignee)
            touch(task, null)
          }
          if (state.preferences[id]) {
            state.preferences[patch.id] = state.preferences[id]
            delete state.preferences[id]
          }
        }
      }
    }
    return empty()
  }

  function areasRequest(method: string, body: string, board: string | null) {
    const options = scope(board, 'areas')
    const areas = options.areas!
    const tasks = scopedTasks(board, 'areas')
    const { name, replacement } = JSON.parse(body)
    const next = method === 'POST' ? name : replacement
    if (next && next !== (method === 'POST' ? null : name) && areas.includes(next)) return error(409, 'Area already exists')
    if (method === 'POST') areas.push(name)
    else {
      options.areas = areas.flatMap((area) => area === name ? replacement ?? [] : area)
      for (const task of tasks.filter((item) => item.area === name)) {
        task.area = replacement
        touch(task, null)
      }
    }
    return Response.json(options.areas)
  }

  async function request(path: string, options: RequestInit = {}): Promise<Response> {
    const { signal, method = 'GET', body } = options
    signal?.throwIfAborted()
    const { pathname, searchParams } = new URL(path, 'https://tasklode.invalid')
    const [, , resource, id, action, ...rest] = pathname.split('/').map(decodeURIComponent)
    const input = typeof body === 'string' ? body : '{}'
    const actor = searchParams.get('as')
    const board = searchParams.get('board')

    function dispatch() {
      switch (resource) {
        case 'about': return Response.json(about)
        case 'repositories': return Response.json(null)
        case 'git':
          if (id === 'commit') return empty()
          return Response.json(id === 'repositories' ? [{ path: '.', ...git }] : git)
        case 'boards': return boardRequest(id, [action, ...rest], method, input, actor)
        case 'settings': return settingsRequest(id, method, input, board)
        case 'statuses': return statusRequest(id, action, method, input, board)
        case 'priorities': return priorityRequest(searchParams.get('id') ?? '', id, method, input, board)
        case 'users': return userRequest(id, method, input, searchParams.get('clear') === 'true')
        case 'areas': return areasRequest(method, input, board)
        case 'me': {
          const browser = searchParams.get('browser')
          const user = state.users.find((item) => item.id === browser) ?? state.users[0]
          if (!id) return Response.json({ user: user?.id ?? null, source: user ? 'browser' : null })
          const key = searchParams.get('user') ?? user?.id
          if (!key || !state.users.some((item) => item.id === key)) return error(404, 'Member not found')
          const preferences = state.preferences[key] ?? {}
          if (method === 'GET') return Response.json({ ...preferences, date_format: parseDateFormat(preferences.date_format) })
          state.preferences[key] = mergePreferences(preferences, JSON.parse(input))
          return empty()
        }
        default: return error(404, 'Unknown demo endpoint')
      }
    }

    if (resource === 'changes') {
      if (searchParams.get('since') === String(state.revision)) {
        await new Promise<void>((resolve) => {
          const timer = setTimeout(done, 25_000)
          function done() {
            clearTimeout(timer)
            changes.removeEventListener('write', done)
            signal?.removeEventListener('abort', done)
            resolve()
          }
          changes.addEventListener('write', done)
          signal?.addEventListener('abort', done)
        })
        signal?.throwIfAborted()
      }
      return Response.json({ fingerprint: String(state.revision) })
    }

    const result = dispatch()
    if (result.ok && method !== 'GET' && resource !== 'git' && !path.endsWith('/open')) save()
    return result
  }

  return request
}

declare const __TASKLODE_DEMO_SEED__: DemoSeed
let backend: ReturnType<typeof createDemoBackend> | undefined

export function demoRequest(path: string, options: RequestInit) {
  let storage: Storage | undefined
  try {
    storage = localStorage
  } catch {
    // Storage is optional.
  }
  backend ??= createDemoBackend(__TASKLODE_DEMO_SEED__, storage)
  return backend(path, options)
}

export function resetDemo() {
  try {
    for (const key of Object.keys(localStorage)) {
      if (key.startsWith('tasklode-')) localStorage.removeItem(key)
    }
  } catch {
    // Reload also resets the in-memory state when storage is unavailable.
  }
  const url = new URL(location.href)
  url.search = ''
  location.replace(url)
}
