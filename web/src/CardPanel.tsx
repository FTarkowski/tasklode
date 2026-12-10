import { useEffect, useId, useLayoutEffect, useRef, useState } from 'react'
import type { KeyboardEvent, ReactNode } from 'react'
import { getTask, RequestError, updateTask } from './api.ts'
import type { Board, TaskDetails, TaskFields, TaskPatch } from './api.ts'
import { bodyPatch, fieldPatch } from './cardPanel.ts'
import { CloseIcon } from './icons.tsx'
import Markdown from 'react-markdown'

type Field = keyof TaskFields | 'body'

function Property({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div className="card-property">
      <span className="card-property-label">{label}</span>
      <div className="card-property-value">{children}</div>
    </div>
  )
}

function errorMessage(error: unknown): string {
  return error instanceof Error ? error.message : 'The request could not be completed.'
}

function keepFocus(event: KeyboardEvent<HTMLDialogElement>) {
  if (event.key !== 'Tab') return
  const controls = Array.from(event.currentTarget.querySelectorAll<HTMLElement>(
    'button:enabled, input:enabled, select:enabled, textarea:enabled, summary',
  )).filter((control) => control.getClientRects().length > 0)
  const edge = event.shiftKey ? controls[0] : controls.at(-1)
  if (document.activeElement === edge) {
    event.preventDefault()
    const next = event.shiftKey ? controls.at(-1) : controls[0]
    next?.focus()
  }
}

export default function CardPanel({
  board, id, locked, onClose, onSaved,
}: {
  board: Board
  id: string
  locked: boolean
  onClose: () => void
  onSaved: () => void
}) {
  const dialogRef = useRef<HTMLDialogElement>(null)
  const closeRef = useRef<HTMLButtonElement>(null)
  const headingId = useId()
  const [reload, setReload] = useState(0)
  const [result, setResult] = useState<{ task: TaskDetails } | { error: string } | null>(null)

  useLayoutEffect(() => {
    const dialog = dialogRef.current
    if (!dialog) return
    dialog.showModal()
    closeRef.current?.focus()
    return () => { dialog.close() }
  }, [])

  useEffect(() => {
    const controller = new AbortController()
    getTask(board.id, id, controller.signal).then(
      (task) => { if (!controller.signal.aborted) setResult({ task }) },
      (error: unknown) => { if (!controller.signal.aborted) setResult({ error: errorMessage(error) }) },
    )
    return () => controller.abort()
  }, [board.id, id, reload])

  function reloadTask() {
    closeRef.current?.focus()
    setResult(null)
    setReload((count) => count + 1)
    onSaved()
  }

  return (
    <dialog
      className="card-panel"
      ref={dialogRef}
      aria-labelledby={headingId}
      aria-modal="true"
      onCancel={(event) => {
        event.preventDefault()
        onClose()
      }}
      onKeyDown={keepFocus}
    >
      <header className="card-panel-header">
        <h2 id={headingId}>{id}</h2>
        <button ref={closeRef} type="button" className="icon-button" aria-label="Close card details" title="Close card details" onClick={onClose}>
          <CloseIcon />
        </button>
      </header>
      {result === null && <p role="status">Loading task…</p>}
      {result && 'error' in result && (
        <div className="card-panel-conflict">
          <p role="alert">{result.error}</p>
          <button type="button" onClick={reloadTask}>Reload</button>
        </div>
      )}
      {result && 'task' in result && (
        <CardDetails initial={result.task} board={board} locked={locked} onSaved={onSaved} onReload={reloadTask} />
      )}
    </dialog>
  )
}

function CardDetails({ initial, board, locked, onSaved, onReload }: {
  initial: TaskDetails
  board: Board
  locked: boolean
  onSaved: () => void
  onReload: () => void
}) {
  const [task, setTask] = useState(initial)
  const [title, setTitle] = useState<string | null>(null)
  const [tag, setTag] = useState('')
  const [body, setBody] = useState<string | null>(null)
  const [saving, setSaving] = useState<Field | null>(null)
  const [failure, setFailure] = useState<{ field: Field; message: string; stale: boolean } | null>(null)
  const [copyStatus, setCopyStatus] = useState('')
  const writing = useRef(false)
  const reloadRef = useRef<HTMLButtonElement>(null)
  const titleRef = useRef<HTMLInputElement>(null)
  const tagRef = useRef<HTMLInputElement>(null)
  const dueRef = useRef<HTMLInputElement>(null)
  const bodyRef = useRef<HTMLTextAreaElement>(null)
  const bodyEditRef = useRef<HTMLButtonElement>(null)
  const wasEditingBody = useRef(false)
  const restoreFocus = useRef<{ control: HTMLElement | null; field: Field } | null>(null)
  const editingBody = body !== null
  const stale = failure?.stale === true

  useLayoutEffect(() => {
    if (stale) reloadRef.current?.focus()
  }, [stale])

  useLayoutEffect(() => {
    if (editingBody) bodyRef.current?.focus()
    else if (wasEditingBody.current && document.activeElement === document.body) bodyEditRef.current?.focus()
    wasEditingBody.current = editingBody
  }, [editingBody])

  useLayoutEffect(() => {
    if (saving || !restoreFocus.current) return
    const { control, field } = restoreFocus.current
    restoreFocus.current = null
    if (stale || locked) return
    const current = document.activeElement
    if (current !== document.body && !(current instanceof HTMLDialogElement) && current !== control) return
    const fallbacks: Partial<Record<Field, HTMLElement | null>> = {
      title: titleRef.current, tags: tagRef.current, due: dueRef.current, body: bodyEditRef.current,
    }
    const target = control?.isConnected && !control.matches(':disabled') ? control : fallbacks[field]
    target?.focus({ preventScroll: true })
  }, [saving, stale, locked])

  async function save(field: Field, patch: TaskPatch | undefined, afterSave?: () => void) {
    if (locked || stale || writing.current) return
    if (!patch) {
      afterSave?.()
      return
    }

    writing.current = true
    restoreFocus.current = { control: document.activeElement instanceof HTMLElement ? document.activeElement : null, field }
    setSaving(field)
    setFailure(null)
    try {
      setTask(await updateTask(board.id, task.id, patch))
      afterSave?.()
      onSaved()
    } catch (error) {
      setFailure({ field, message: errorMessage(error), stale: error instanceof RequestError && error.status === 409 })
    } finally {
      writing.current = false
      setSaving(null)
    }
  }

  function saveField<K extends keyof TaskFields>(key: K, value: TaskFields[K], afterSave?: () => void) {
    void save(key, fieldPatch(task, key, value), afterSave)
  }

  function feedback(field: Field) {
    if (saving === field) return <small className="card-field-feedback" role="status">Saving…</small>
    if (failure?.field === field && !stale) return <small className="card-field-feedback editor-error" role="alert">{failure.message}</small>
  }

  async function copyPath() {
    try {
      await navigator.clipboard.writeText(task.path)
      setCopyStatus('Copied')
    } catch {
      setCopyStatus('Select the path to copy it.')
    }
  }

  function addTag() {
    const next = tag.trim()
    if (!next) return
    saveField('tags', task.tags.includes(next) ? task.tags : [...task.tags, next], () => setTag(''))
  }

  return (
    <>
      <div className="card-panel-path">
        <span>{task.path}</span>
        <button type="button" onClick={() => void copyPath()} aria-label="Copy file path">Copy</button>
        {copyStatus && <span role="status">{copyStatus}</span>}
      </div>
      {stale && (
        <div className="card-panel-conflict">
          <p role="alert">This task changed on disk</p>
          <button ref={reloadRef} type="button" onClick={onReload}>Reload</button>
        </div>
      )}
      <fieldset className="card-panel-fields" disabled={saving !== null || stale}>
        <legend className="visually-hidden">Task details</legend>
        {locked ? <h3 className="card-panel-title">{task.title}</h3> : (
          <form className="card-title-form" onSubmit={(event) => {
            event.preventDefault()
            if (title !== null) saveField('title', title.trim(), () => setTitle(null))
          }}>
            <input ref={titleRef} className="card-panel-title" aria-label="Title" value={title ?? task.title}
              onChange={(event) => setTitle(event.target.value)} />
            {title !== null && title !== task.title && <button type="submit" className="card-panel-save">Save</button>}
            {feedback('title')}
          </form>
        )}
        <div className="card-properties">
          <Property label="Status">
            {locked ? board.columns.find(({ id }) => id === task.status)?.name ?? task.status : (
              <select aria-label="Status" value={task.status} onChange={(event) => saveField('status', event.target.value)}>
                {board.columns.map(({ id, name }) => <option key={id} value={id}>{name}</option>)}
              </select>
            )}
            {feedback('status')}
          </Property>
          <Property label="Priority">
            {locked ? task.priority ?? 'None' : (
              <select aria-label="Priority" value={task.priority ?? ''} onChange={(event) => saveField('priority', event.target.value || null)}>
                <option value="">None</option>
                {task.priority && !board.priorities.includes(task.priority) && <option value={task.priority}>{task.priority}</option>}
                {board.priorities.map((priority) => <option key={priority} value={priority}>{priority}</option>)}
              </select>
            )}
            {feedback('priority')}
          </Property>
          <Property label="Assignees">
            {locked || board.users.length === 0 ? task.assignees.join(', ') || 'None' : (
              <details className="card-assignees">
                <summary aria-label={`Assignees: ${task.assignees.join(', ') || 'None'}`}>{task.assignees.join(', ') || 'None'}</summary>
                <div className="assignee-options">
                  {board.users.map(({ id }) => (
                    <label key={id}>
                      <input type="checkbox" checked={task.assignees.includes(id)} onChange={(event) => {
                        const assignees = event.target.checked ? [...task.assignees, id] : task.assignees.filter((user) => user !== id)
                        saveField('assignees', assignees)
                      }} />
                      {id}
                    </label>
                  ))}
                </div>
              </details>
            )}
            {feedback('assignees')}
          </Property>
          <Property label="Tags">
            {task.tags.length > 0 && (
              <ul className="card-tags" aria-label="Tags">
                {task.tags.map((label, index) => (
                  <li key={JSON.stringify([label, index])}>
                    {label}
                    {!locked && (
                      <button type="button" aria-label={`Remove tag ${label}`}
                        onClick={() => saveField('tags', task.tags.filter((_, position) => position !== index))}>
                        <CloseIcon />
                      </button>
                    )}
                  </li>
                ))}
              </ul>
            )}
            {locked ? task.tags.length === 0 && 'None' : (
              <form className="card-field-actions" onSubmit={(event) => { event.preventDefault(); addTag() }}>
                <input ref={tagRef} aria-label="New tag" placeholder="Add tag" value={tag} onChange={(event) => setTag(event.target.value)} />
                <button type="submit" disabled={!tag.trim()}>Add</button>
              </form>
            )}
            {feedback('tags')}
          </Property>
          <Property label="Due">
            {locked ? task.due ?? 'None' : (
              <div className="card-field-actions">
                <input ref={dueRef} type="date" aria-label="Due date" value={task.due ?? ''} onChange={(event) => {
                  if (event.target.value) saveField('due', event.target.value)
                }} />
                {task.due && <button type="button" onClick={() => saveField('due', null)}>Clear</button>}
              </div>
            )}
            {feedback('due')}
          </Property>
          <Property label="Created"><time dateTime={task.created}>{task.created}</time></Property>
          <Property label="Updated">{task.updated ? <time dateTime={task.updated}>{task.updated}</time> : '—'}</Property>
        </div>
        <section className="card-body">
          <header>
            <h3>Body</h3>
            {!locked && !editingBody && (
              <button ref={bodyEditRef} type="button" onClick={() => setBody(task.body.replace(/\r\n/g, '\n'))}>Edit</button>
            )}
          </header>
          {!locked && body !== null ? (
            <form onSubmit={(event) => {
              event.preventDefault()
              const patch = bodyPatch(task, body)
              if (patch) void save('body', patch, () => setBody(null))
              else setBody(null)
            }}>
              <textarea ref={bodyRef} aria-label="Task body" value={body} onChange={(event) => setBody(event.target.value)} />
              <div className="editor-actions">
                <button type="button" onClick={() => setBody(null)}>Cancel</button>
                <button type="submit" className="card-panel-save">Save</button>
              </div>
            </form>
          ) : (
            // Task text is untrusted: raw HTML is not rendered, unsafe URLs are dropped, and remote images are not loaded.
            <div className="card-body-text markdown">
              {task.body.trim()
                ? <Markdown skipHtml disallowedElements={['img']} components={{ a: ({ node: _node, ...link }) => <a {...link} target="_blank" rel="noreferrer noopener" /> }}>{task.body}</Markdown>
                : <p>No body yet.</p>}
            </div>
          )}
          {feedback('body')}
        </section>
      </fieldset>
    </>
  )
}
