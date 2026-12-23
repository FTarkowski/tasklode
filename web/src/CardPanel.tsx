import { lazy, Suspense, useEffect, useId, useLayoutEffect, useRef, useState } from 'react'
import type { KeyboardEvent, ReactNode } from 'react'
import { addNote, archiveTask, getTask, openTaskFile, RequestError, updateTask, updateTaskLinks } from './api.ts'
import type { Board, LinkTask, TaskDetails, TaskFields } from './api.ts'
import LinkedTasks from './LinkedTasks.tsx'
import ActionMenu from './ActionMenu.tsx'
import MarkPicker from './MarkPicker.tsx'
import PriorityMark from './PriorityMark.tsx'
import PriorityPicker from './PriorityPicker.tsx'
import StatusMark from './StatusMark.tsx'
import AssigneePicker from './AssigneePicker.tsx'
import { keepFocus, useBackdropDismiss } from './useBackdropDismiss.ts'
import { bodyPatch, cardUrl, editDraft, fieldPatch } from './cardPanel.ts'
import type { TaskDraft } from './cardPanel.ts'
import { handoffRange } from './handoff.ts'
import type { HandoffRange } from './handoff.ts'
import { CloseIcon, MoreIcon } from './icons.tsx'
import { t } from './i18n/index.ts'

function PlainMarkdown({ children }: { children?: string | null }) {
  return <div className="markdown-plain">{children?.replace(/<!--[\s\S]*?(?:-->|$)/g, '')}</div>
}

// shortcut: a failed chunk leaves the preview as plain text until the page reloads, add a retry if needed.
const Markdown = lazy(() => import('react-markdown').catch(() => ({ default: PlainMarkdown })))

type Field = keyof TaskFields | 'body' | 'note' | 'links'
const noteLimit = 500

function selectPreview(event: KeyboardEvent<HTMLDivElement>) {
  if (event.defaultPrevented || !(event.ctrlKey || event.metaKey) ||
    event.altKey || event.shiftKey || event.key.toLowerCase() !== 'a') return
  if (event.target instanceof HTMLElement &&
    (event.target.isContentEditable || event.target.matches('input, textarea, select'))) return

  const selection = window.getSelection()
  if (!selection) return
  event.preventDefault()
  selection.selectAllChildren(event.currentTarget)
}

function MarkdownPreview({ task, handoff, section = 'body' }: {
  task: TaskDetails; handoff?: HandoffRange; section?: 'body' | 'notes' | 'handoff'
}) {
  const ranges = [task.notes, handoff].filter((range) => range !== undefined).sort((a, b) => a.start - b.start)
  const range = section === 'notes' ? task.notes : handoff
  let text = task.body
  if (section === 'body') {
    for (const hidden of ranges.toReversed()) {
      text = text.slice(0, hidden.start) + text.slice(hidden.end)
    }
  } else {
    text = range ? text.slice(range.content_start, range.end) : ''
  }
  if (!text.trim()) {
    if (section === 'handoff') return null
    return <p>{t(section === 'notes' ? 'card.notes.empty' : 'card.body.empty')}</p>
  }
  // Task text is untrusted. Drop raw HTML, unsafe URLs and remote images.
  return (
    <Suspense fallback={<PlainMarkdown>{text}</PlainMarkdown>}>
      <Markdown skipHtml disallowedElements={['img']}
        // Parse the full body so reference links can resolve across sections.
        allowElement={(node, _index, parent) => {
          const offset = node.position?.start.offset
          if (parent?.type !== 'root' || offset === undefined) return true
          return section === 'body' ? ranges.every(({ start, end }) => offset < start || offset >= end)
            : !!range && offset >= range.content_start && offset < range.end
        }}
        components={{ a: ({ node: _node, ...link }) => <a {...link} target="_blank" rel="noreferrer noopener" /> }}>
        {task.body}
      </Markdown>
    </Suspense>
  )
}

function Property({ label, htmlFor, children }: { label: string; htmlFor?: string; children: ReactNode }) {
  return (
    <div className="card-property">
      {htmlFor
        ? <label className="card-property-label field-label" htmlFor={htmlFor}>{label}</label>
        : <span className="card-property-label">{label}</span>}
      <div className="card-property-value">{children}</div>
    </div>
  )
}

function errorMessage(error: unknown): string {
  return error instanceof Error ? error.message : t('request.incomplete')
}

export default function CardPanel({
  board, id, locked, offline, fingerprint, covered, onClose, onNavigate,
}: {
  board: Board
  id: string
  locked: boolean
  offline: boolean
  fingerprint?: string
  covered: boolean
  onClose: () => void
  onNavigate: (target: LinkTask) => void
}) {
  const dialogRef = useRef<HTMLDialogElement>(null)
  const closeRef = useRef<HTMLButtonElement>(null)
  const keepEditingRef = useRef<HTMLButtonElement>(null)
  const backdropDismiss = useBackdropDismiss(requestClose)
  const reading = useRef<AbortController | null>(null)
  const headingId = useId()
  const discardId = useId()
  const [reload, setReload] = useState(0)
  const [result, setResult] = useState<{ task?: TaskDetails; error?: string; missing?: boolean } | null>(null)
  const [draft, setDraft] = useState<TaskDraft | null>(null)
  const [editingBody, setEditingBody] = useState(false)
  const [dismissedVersion, setDismissedVersion] = useState<string>()
  const [saving, setSaving] = useState<Field | null>(null)
  const [action, setAction] = useState<'open' | 'archive' | null>(null)
  const [actionError, setActionError] = useState('')
  const [confirmClose, setConfirmClose] = useState(false)
  // A typed but unsent note counts as unsaved work, like a title or body draft.
  const [notePending, setNotePending] = useState(false)
  const unsaved = draft !== null || notePending
  const [navigation, setNavigation] = useState<LinkTask>()
  const [copyStatus, setCopyStatus] = useState<{ text: string } | null>(null)
  const task = draft?.base ?? result?.task
  const column = board.columns.find(({ id }) => id === task?.status)
  const path = result?.task?.path
  const missing = result?.missing === true
  const diskVersion = result?.task?.version
  const changedOnDisk = !missing && draft && diskVersion && diskVersion !== draft.base.version && diskVersion !== dismissedVersion
  const body = editingBody && task ? draft?.body ?? task.body.replace(/\r\n/g, '\n') : null

  useLayoutEffect(() => {
    const dialog = dialogRef.current
    if (covered || !dialog || dialog.open) return
    dialog.showModal()
    closeRef.current?.focus()
  }, [covered])

  useLayoutEffect(() => {
    if (confirmClose) keepEditingRef.current?.focus()
  }, [confirmClose])

  useEffect(() => {
    if (offline || saving || action === 'archive') return
    const controller = new AbortController()
    reading.current = controller
    getTask(board.id, id, controller.signal).then(
      (task) => { if (!controller.signal.aborted) setResult({ task }) },
      (error: unknown) => {
        if (controller.signal.aborted) return
        const missing = error instanceof RequestError && error.status === 404
        setResult((previous) => ({ task: previous?.task, missing, error: missing ? undefined : errorMessage(error) }))
      },
    )
    return () => controller.abort()
  }, [board.id, id, fingerprint, reload, saving, action, offline])

  useEffect(() => {
    if (!copyStatus) return
    const timer = window.setTimeout(() => setCopyStatus(null), 1600)
    return () => window.clearTimeout(timer)
  }, [copyStatus])

  function reloadTask() {
    closeRef.current?.focus()
    setEditingBody(false)
    setDraft(null)
    setNotePending(false)
    setConfirmClose(false)
    setDismissedVersion(undefined)
    setActionError('')
    setReload((count) => count + 1)
  }

  function changeDraft(field: 'title' | 'body', value: string | null) {
    if (task) setDraft((previous) => editDraft(task, previous, field, value))
  }

  function changeBody(next: string | null) {
    setEditingBody(next !== null)
    changeDraft('body', next)
    setConfirmClose(false)
  }

  function requestClose() {
    if (saving === 'body' || saving === 'note' || saving === 'links') return
    setNavigation(undefined)
    if (unsaved) {
      setConfirmClose(true)
      return
    }
    onClose()
  }

  async function copy(text: string) {
    try {
      await navigator.clipboard.writeText(text)
      setCopyStatus({ text: t('card.feedback.copied') })
    } catch {
      setCopyStatus({ text: t('card.feedback.copyError') })
    }
  }

  async function runAction(next: 'open' | 'archive') {
    if (locked || missing || action || saving) return
    if (next === 'archive' && !window.confirm(t('card.archiveConfirm', { id }))) return
    if (next === 'archive') reading.current?.abort()
    setAction(next)
    setActionError('')
    try {
      if (next === 'archive') {
        await archiveTask(board.id, id)
        setResult((previous) => ({ task: previous?.task, missing: true }))
      } else {
        await openTaskFile(board.id, id)
      }
    } catch (error) {
      if (error instanceof RequestError && error.status === 404) {
        setResult((previous) => ({ task: previous?.task, missing: true }))
      } else {
        setActionError(errorMessage(error))
      }
    } finally {
      setAction(null)
    }
  }

  function focusDraft() {
    const control = body !== null ? 'textarea:enabled' : draft ? '.card-title-form input:enabled' : '.card-notes input:enabled'
    const target = dialogRef.current?.querySelector<HTMLElement>(control) ?? closeRef.current
    target?.focus({ preventScroll: true })
  }

  return (
    <dialog
      className="card-panel"
      ref={dialogRef}
      aria-labelledby={headingId}
      aria-modal="true"
      onCancel={(event) => {
        event.preventDefault()
        requestClose()
      }}
      {...backdropDismiss}
      onKeyDown={keepFocus}
    >
      <header className="card-panel-header">
        <h2 id={headingId}>{task && <StatusMark name={column?.name ?? task.status} color={column?.color} dotOnly />}{id}</h2>
        <div className="card-panel-path">
          {path && <span className="card-file-path" title={path}>{path}</span>}
          {copyStatus && <span className="card-copy-status" role="status">{copyStatus.text}</span>}
        </div>
        <ActionMenu label={t('card.menu.label')} className="icon-button" groups={[
          { actions: [
            { label: t('card.menu.copyId'), run: () => void copy(id) },
            { label: t('card.menu.copyLink'), run: () => void copy(cardUrl(location.href, board.id, id).href) },
            ...(path ? [{ label: t('card.menu.copyPath'), run: () => void copy(path) }] : []),
            ...(!locked && !missing && task ? [
              { label: t('card.menu.openEditor'), disabled: action !== null || saving !== null, run: () => void runAction('open') },
              { label: t('card.menu.archive'), danger: true, disabled: action !== null || saving !== null, run: () => void runAction('archive') },
            ] : []),
          ] },
        ]}>
          <MoreIcon />
        </ActionMenu>
        <button ref={closeRef} type="button" className="icon-button" aria-label={t('card.close')} title={t('card.close')}
          disabled={saving === 'body' || saving === 'note' || saving === 'links'} onClick={requestClose}>
          <CloseIcon />
        </button>
      </header>
      {confirmClose && (
        <div className="card-panel-discard" role="group" aria-labelledby={discardId}>
          <p id={discardId}>{t('card.discardConfirm')}</p>
          <div className="editor-actions">
            <button ref={keepEditingRef} type="button" onClick={() => {
              setConfirmClose(false)
              focusDraft()
            }}>{t('card.keepEditing')}</button>
            <button type="button" className="danger-action" onClick={() => navigation ? onNavigate(navigation) : onClose()}>{t('common.discard')}</button>
          </div>
        </div>
      )}
      <div className="card-panel-content" role="region" aria-label={t('card.content')} tabIndex={0}>
        {result === null && <p role="status">{t('card.loading')}</p>}
        {missing && <p className="card-panel-conflict" role="status">{t('card.missing')}</p>}
        {actionError && <p className="card-panel-conflict" role="alert">{actionError}</p>}
        {result?.error && (
          <div className="card-panel-conflict">
            <p role="alert">{result.error}</p>
            <button type="button" disabled={saving !== null || action !== null} onClick={reloadTask}>{t('common.reload')}</button>
          </div>
        )}
        {task && <CardDetails key={reload} task={task} board={board} locked={locked} disabled={missing || action !== null}
          body={body} onBodyChange={changeBody} title={draft?.title} onTitleChange={(title) => changeDraft('title', title)}
          onNotePendingChange={setNotePending}
          onNavigate={(target) => {
            if (unsaved) {
              setNavigation(target)
              setConfirmClose(true)
            } else {
              onNavigate(target)
            }
          }}
          changedOnDisk={Boolean(changedOnDisk)} onKeepEditing={() => {
            setDismissedVersion(diskVersion)
            focusDraft()
          }} saving={saving}
          onSavingChange={(field) => {
            if (field) reading.current?.abort()
            if (field === 'body') setConfirmClose(false)
            setSaving(field)
          }}
          onTaskChange={(next) => {
            setResult({ task: next })
            setDraft((previous) => previous ? { ...previous, base: next } : null)
          }} onReload={reloadTask} />}
      </div>
    </dialog>
  )
}

function CardDetails({ task, board, locked, disabled, body, onBodyChange, title, onTitleChange, changedOnDisk, onKeepEditing, saving, onSavingChange, onTaskChange, onReload, onNavigate, onNotePendingChange }: {
  task: TaskDetails
  board: Board
  locked: boolean
  disabled: boolean
  body: string | null
  onBodyChange: (body: string | null) => void
  title?: string
  onTitleChange: (title: string | null) => void
  changedOnDisk: boolean
  onKeepEditing: () => void
  saving: Field | null
  onSavingChange: (field: Field | null) => void
  onTaskChange: (task: TaskDetails) => void
  onReload: () => void
  onNavigate: (target: LinkTask) => void
  onNotePendingChange: (pending: boolean) => void
}) {
  const fieldsId = useId()
  const [tag, setTag] = useState('')
  const [note, setNote] = useState('')
  const notePending = note.trim() !== ''
  useEffect(() => onNotePendingChange(notePending), [notePending, onNotePendingChange])
  const [failure, setFailure] = useState<{ field: Field; message: string; stale: boolean } | null>(null)
  const writing = useRef(false)
  const reloadRef = useRef<HTMLButtonElement>(null)
  const titleRef = useRef<HTMLInputElement>(null)
  const tagRef = useRef<HTMLInputElement>(null)
  const noteRef = useRef<HTMLInputElement>(null)
  const notesRef = useRef<HTMLDivElement>(null)
  // Long note lists scroll on their own; keep the newest note, next to the input, in view.
  useLayoutEffect(() => {
    const list = notesRef.current
    if (list) list.scrollTop = list.scrollHeight
  }, [task.version])
  const dueRef = useRef<HTMLInputElement>(null)
  const bodyRef = useRef<HTMLTextAreaElement>(null)
  const bodyEditRef = useRef<HTMLButtonElement>(null)
  const wasEditingBody = useRef(false)
  const restoreFocus = useRef<{ control: HTMLElement | null; field: Field } | null>(null)
  const editingBody = body !== null
  const handoff = task.has_handoff ? handoffRange(task.body) : undefined
  const stale = failure?.stale === true
  const noteTooLong = Array.from(note).length > noteLimit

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
      title: titleRef.current, tags: tagRef.current, due: dueRef.current, body: bodyEditRef.current, note: noteRef.current,
    }
    const target = control?.isConnected && !control.matches(':disabled') ? control : fallbacks[field]
    target?.focus({ preventScroll: true })
  }, [saving, stale, locked])

  async function save(field: Field, write: (() => Promise<TaskDetails>) | undefined, afterSave?: () => void) {
    if (locked || disabled || stale || writing.current) return
    if (!write) {
      afterSave?.()
      return
    }

    writing.current = true
    restoreFocus.current = { control: document.activeElement instanceof HTMLElement ? document.activeElement : null, field }
    onSavingChange(field)
    setFailure(null)
    try {
      onTaskChange(await write())
      afterSave?.()
    } catch (error) {
      setFailure({ field, message: errorMessage(error), stale: error instanceof RequestError && error.status === 409 })
    } finally {
      writing.current = false
      onSavingChange(null)
    }
  }

  function saveField<K extends keyof TaskFields>(key: K, value: TaskFields[K], afterSave?: () => void) {
    const patch = fieldPatch(task, key, value)
    void save(key, patch && (() => updateTask(board.id, task.id, patch)), afterSave)
  }

  function feedback(field: Field) {
    if (saving === field) return <small className="card-field-feedback" role="status">{t('common.saving')}</small>
    if (failure?.field === field && !stale) return <small className="card-field-feedback editor-error" role="alert">{failure.message}</small>
  }

  const column = board.columns.find(({ id }) => id === task.status)

  const moves = task.scheduled_moves ?? []
  const columnName = (id: string) => board.columns.find((c) => c.id === id)?.name ?? id

  function addTag() {
    const next = tag.trim()
    if (!next) return
    saveField('tags', task.tags.includes(next) ? task.tags : [...task.tags, next], () => setTag(''))
  }

  return (
    <>
      {(stale || changedOnDisk) && !disabled && (
        <div className="card-panel-conflict">
          <p role={stale ? 'alert' : 'status'}>{t('card.changedOnDisk')}</p>
          <div className="editor-actions">
            <button ref={reloadRef} type="button" disabled={saving !== null} onClick={onReload}>{t('common.reload')}</button>
            {!stale && <button type="button" disabled={saving !== null} onClick={onKeepEditing}>{t('card.keepEditing')}</button>}
          </div>
        </div>
      )}
      <fieldset className="card-panel-fields" disabled={disabled || saving !== null || stale}>
        <legend className="visually-hidden">{t('card.details')}</legend>
        {locked ? <h3 className="card-panel-title">{task.title}</h3> : (
          <form className="card-title-form" onSubmit={(event) => {
            event.preventDefault()
            if (title !== undefined) saveField('title', title.trim(), () => onTitleChange(null))
          }}>
            <input ref={titleRef} className="card-panel-title" aria-label={t('field.title')} value={title ?? task.title}
              onChange={(event) => {
                if (failure?.field === 'title' && !stale) setFailure(null)
                onTitleChange(event.target.value)
              }} />
            {title !== undefined && <button type="submit" className="card-panel-save">{t('common.save')}</button>}
            {failure?.field === 'title' && !stale
              ? <p className="card-title-error" role="alert">{failure.message}</p>
              : feedback('title')}
          </form>
        )}
        <div className="card-properties">
          <Property label={t('field.status')} htmlFor={locked ? undefined : `${fieldsId}-status`}>
            {locked ? <StatusMark name={column?.name ?? task.status} color={column?.color} /> : (
              <MarkPicker triggerId={`${fieldsId}-status`} label={t('field.status')} value={task.status} onChange={(value) => saveField('status', value)}
                options={board.columns.map(({ id, name, color }) => ({
                  value: id, label: name, mark: <StatusMark name={name} color={color} />,
                }))} />
            )}
            {feedback('status')}
          </Property>
          {(task.area || !!board.areas?.length) && (
            <Property label={t('field.area')} htmlFor={locked ? undefined : `${fieldsId}-area`}>
              {locked ? task.area ?? t('common.none') : (
                <select id={`${fieldsId}-area`} value={task.area ?? ''} onChange={(event) => saveField('area', event.target.value || null)}>
                  <option value="">{t('common.none')}</option>
                  {task.area && !board.areas?.includes(task.area) && <option value={task.area}>{task.area}</option>}
                  {board.areas?.map((area) => <option key={area} value={area}>{area}</option>)}
                </select>
              )}
              {feedback('area')}
            </Property>
          )}
          <Property label={t('field.priority')} htmlFor={locked ? undefined : `${fieldsId}-priority`}>
            {locked ? (task.priority ? <PriorityMark priority={task.priority} /> : t('common.none')) : (
              <PriorityPicker triggerId={`${fieldsId}-priority`} priorities={board.priorities} value={task.priority ?? ''} onChange={(value) => saveField('priority', value || null)} />
            )}
            {feedback('priority')}
          </Property>
          <Property label={t('field.assignees')} htmlFor={locked ? undefined : `${fieldsId}-assignees`}>
            {locked ? task.assignees.join(', ') || t('common.none') : (
              <AssigneePicker triggerId={`${fieldsId}-assignees`} value={task.assignees.join(', ') || t('common.none')}>
                {board.users.map(({ id, name }) => (
                  <label key={id}>
                    <input type="checkbox" checked={task.assignees.includes(id)} onChange={(event) => {
                      const assignees = event.target.checked ? [...task.assignees, id] : task.assignees.filter((user) => user !== id)
                      saveField('assignees', assignees)
                    }} />
                    {name ? t('people.nameWithId', { name, id }) : id}
                  </label>
                ))}
              </AssigneePicker>
            )}
            {feedback('assignees')}
          </Property>
          <Property label={t('field.tags')} htmlFor={locked ? undefined : `${fieldsId}-tags`}>
            {task.tags.length > 0 && (
              <ul className="card-tags" aria-label={t('field.tags')}>
                {task.tags.map((label, index) => (
                  <li key={JSON.stringify([label, index])}>
                    {label}
                    {!locked && (
                      <button type="button" aria-label={t('card.tag.remove', { tag: label })}
                        onClick={() => saveField('tags', task.tags.filter((_, position) => position !== index))}>
                        <CloseIcon />
                      </button>
                    )}
                  </li>
                ))}
              </ul>
            )}
            {locked ? task.tags.length === 0 && t('common.none') : (
              <form className="card-field-actions" onSubmit={(event) => { event.preventDefault(); addTag() }}>
                <input id={`${fieldsId}-tags`} ref={tagRef} aria-label={t('card.tag.new')} placeholder={t('card.tag.add')} value={tag} onChange={(event) => setTag(event.target.value)} />
                <button type="submit" disabled={!tag.trim()}>{t('common.add')}</button>
              </form>
            )}
            {feedback('tags')}
          </Property>
          <Property label={t('field.due')} htmlFor={locked ? undefined : `${fieldsId}-due`}>
            {locked ? task.due ?? t('common.none') : (
              <div className="card-field-actions">
                <input id={`${fieldsId}-due`} ref={dueRef} type="date" aria-label={t('card.due.label')} value={task.due ?? ''} onChange={(event) => {
                  if (event.target.value) saveField('due', event.target.value)
                }} />
                {task.due && <button type="button" onClick={() => saveField('due', null)}>{t('common.clear')}</button>}
              </div>
            )}
            {feedback('due')}
          </Property>
          <details className="card-schedule">
            <summary>{t('schedule.title')}</summary>
            {!locked && <small id={`${fieldsId}-hint`}>{t('schedule.hint')}</small>}
            <Property label={t('schedule.start')} htmlFor={locked ? undefined : `${fieldsId}-start`}>
              {locked ? task.start ?? t('common.none') : (
                <form key={task.start} onSubmit={(event) => {
                  event.preventDefault()
                  const value = new FormData(event.currentTarget).get('start')?.toString().trim()
                  saveField('start', value || null)
                }}>
                  <input id={`${fieldsId}-start`} name="start" defaultValue={task.start ?? ''} aria-describedby={`${fieldsId}-hint`} />
                  <div className="card-field-actions">
                    <button type="submit">{t('common.save')}</button>
                    {task.start && <button type="button" onClick={() => saveField('start', null)}>{t('common.clear')}</button>}
                  </div>
                </form>
              )}
              {feedback('start')}
            </Property>
            <Property label={t('schedule.moves')}>
              {locked && !moves.length && t('common.none')}
              {moves.map((move, index) => (
                <div key={index}>
                  <div>{t('schedule.entry', { at: move.at, from: move.from ? columnName(move.from) : t('schedule.any'), to: columnName(move.to) })}</div>
                  {!locked && <button type="button" onClick={() => saveField('scheduled_moves', moves.filter((_, i) => i !== index))}>
                    {t('schedule.remove')}
                  </button>}
                </div>
              ))}
              {!locked && <form onSubmit={(event) => {
                event.preventDefault()
                const form = event.currentTarget
                const data = new FormData(form)
                const at = String(data.get('at')).trim()
                const to = String(data.get('to'))
                const from = String(data.get('from')) || undefined
                saveField('scheduled_moves', [...moves, { at, to, from }], () => form.reset())
              }}>
                <label>{t('schedule.at')}<input name="at" required aria-describedby={`${fieldsId}-hint`} /></label>
                <label>{t('schedule.from')}
                  <select name="from">
                    <option value="">{t('schedule.any')}</option>
                    {board.columns.map((c) => <option key={c.id} value={c.id}>{c.name}</option>)}
                  </select>
                </label>
                <label>{t('schedule.to')}
                  <select name="to" required>
                    <option value="">{t('schedule.to')}</option>
                    {board.columns.map((c) => <option key={c.id} value={c.id}>{c.name}</option>)}
                  </select>
                </label>
                <button type="submit">{t('common.add')}</button>
              </form>}
              {feedback('scheduled_moves')}
            </Property>
          </details>
          <Property label={t('field.created')}><time dateTime={task.created}>{task.created}</time></Property>
          <Property label={t('field.updated')}>{task.updated ? <time dateTime={task.updated}>{task.updated}</time> : '—'}</Property>
        </div>
        <LinkedTasks board={board} task={task} locked={locked} navigate={onNavigate} feedback={feedback('links')}
          save={(owner, change, afterSave) => void save('links', async () => {
            await updateTaskLinks(owner.board, owner.id, owner.version, change)
            return getTask(board.id, task.id)
          }, afterSave)} />
        <section className="card-body">
          <header>
            <h3>{t('card.body.title')}</h3>
            {!locked && !editingBody && (
              <button ref={bodyEditRef} type="button" onClick={() => onBodyChange(task.body.replace(/\r\n/g, '\n'))}>{t('card.body.edit')}</button>
            )}
          </header>
          {!locked && body !== null ? (
            <form onSubmit={(event) => {
              event.preventDefault()
              const patch = bodyPatch(task, body)
              if (patch) void save('body', () => updateTask(board.id, task.id, patch), () => onBodyChange(null))
              else onBodyChange(null)
            }}>
              <textarea ref={bodyRef} aria-label={t('card.body.label')} value={body} onChange={(event) => onBodyChange(event.target.value)} />
              <div className="editor-actions">
                <button type="button" onClick={() => onBodyChange(null)}>{t('common.cancel')}</button>
                <button type="submit" className="card-panel-save">{t('common.save')}</button>
              </div>
            </form>
          ) : (
            <div className="card-body-text markdown" tabIndex={-1} onKeyDown={selectPreview}>
              <MarkdownPreview task={task} handoff={handoff} />
            </div>
          )}
          {handoff && !editingBody && (
            <section className="card-handoff">
              <h3>{t('card.handoff')}</h3>
              <div className="markdown"><MarkdownPreview task={task} handoff={handoff} section="handoff" /></div>
            </section>
          )}
          {feedback('body')}
          <section className="card-notes">
            <h3>{t('card.notes.title')}</h3>
            <div ref={notesRef} className="markdown card-notes-list" tabIndex={-1} onKeyDown={selectPreview}><MarkdownPreview task={task} section="notes" /></div>
            {!locked && (
              <form className="card-note-form" onSubmit={(event) => {
                event.preventDefault()
                if (editingBody || noteTooLong || !note.trim()) return
                void save('note', () => addNote(board.id, task.id, { version: task.version, text: note }), () => setNote(''))
              }}>
                <input ref={noteRef} aria-label={t('card.notes.placeholder')} placeholder={t('card.notes.placeholder')} value={note}
                  onChange={(event) => setNote(event.target.value)} />
                <button type="submit" disabled={editingBody || noteTooLong || !note.trim()}>{t('card.notes.add')}</button>
              </form>
            )}
            {!locked && editingBody && <small className="card-field-feedback">{t('card.notes.editingBody')}</small>}
            {!locked && noteTooLong && <small className="editor-error" role="status">{t('card.notes.tooLong', { limit: noteLimit })}</small>}
            {feedback('note')}
          </section>
        </section>
      </fieldset>
    </>
  )
}
