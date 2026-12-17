import { useEffect, useRef, useState } from 'react'
import Field from './Field.tsx'
import { changeBoard, getBoardSettings, RequestError } from './api.ts'
import type { BoardSettingsData } from './api.ts'
import BoardImportDialog from './BoardImportDialog.tsx'
import ActionMenu from './ActionMenu.tsx'
import EditorDialog from './EditorDialog.tsx'
import { MoreIcon } from './icons.tsx'
import { t } from './i18n/index.ts'

type BoardAction = { trigger: HTMLButtonElement; version: string } & (
  { kind: 'add' } | { kind: 'import' } | { kind: 'rename' | 'remove'; id: string }
  | { kind: 'folder'; id: string; path: string }
)

export default function BoardManager({ refresh, disabled, onChanged }: {
  refresh?: string
  disabled: boolean
  onChanged: (id?: string, replacement?: string) => void
}) {
  const [settings, setSettings] = useState<BoardSettingsData>()
  const [loadError, setLoadError] = useState(false)
  const [revision, setRevision] = useState(0)
  const [action, setAction] = useState<BoardAction>()
  const addButton = useRef<HTMLButtonElement>(null)

  useEffect(() => {
    const controller = new AbortController()
    void getBoardSettings(controller.signal).then((data) => {
      if (controller.signal.aborted) return
      setSettings(data)
      setLoadError(false)
    }).catch(() => {
      if (!controller.signal.aborted) setLoadError(true)
    })
    return () => controller.abort()
  }, [refresh, revision])

  const readOnly = disabled || settings?.read_only || loadError
  const canEdit = settings !== undefined && !readOnly
  const removing = action?.kind === 'remove'
  const adding = action?.kind === 'add'
  const changingFolder = action?.kind === 'folder'
  const label = t(removing ? 'boardSettings.remove' : adding ? 'boardSettings.add'
    : changingFolder ? 'boardSettings.changeFolder' : 'boardSettings.rename')

  async function submit(data: FormData) {
    if (!action || action.kind === 'import') return
    const id = String(data.get('id') ?? '')
    const version = action.version
    try {
      if (action.kind === 'add') {
        await changeBoard('POST', { version, id, path: String(data.get('path')) })
        onChanged()
      } else if (action.kind === 'rename') {
        await changeBoard('PATCH', { version, id: action.id, replacement: id })
        onChanged(action.id, id)
      } else if (action.kind === 'folder') {
        await changeBoard('PATCH', { version, id: action.id, path: String(data.get('path')) })
        onChanged()
      } else {
        await changeBoard('DELETE', { version, id: action.id })
        onChanged(action.id)
      }
      setRevision((value) => value + 1)
    } catch (error) {
      if (error instanceof RequestError && (error.status === 409 || error.status === 404)) {
        setRevision((value) => value + 1)
        throw new Error(t('boardSettings.conflict'))
      }
      if (error instanceof RequestError && error.status === 400) {
        throw new Error(t(adding ? 'boardSettings.invalidAdd' : changingFolder ? 'boardSettings.invalidFolder' : 'boardSettings.invalidId'))
      }
      throw new Error(t('boardSettings.saveError'))
    }
  }

  return (
    <section className="settings-group">
      <div className="settings-group-header">
        <h3>{t('boardSettings.heading')}</h3>
        <div className="settings-tools">
          <button ref={addButton} type="button" disabled={!canEdit}
            onClick={(event) => settings && setAction({ kind: 'add', trigger: event.currentTarget, version: settings.version })}>
            {t('boardSettings.add')}
          </button>
          <button type="button" disabled={!canEdit || import.meta.env.MODE === 'demo'}
            onClick={(event) => settings && setAction({ kind: 'import', trigger: event.currentTarget, version: settings.version })}>
            {t('boardSettings.import')}
          </button>
        </div>
      </div>
      {loadError && <p className="editor-error" role="alert">
        {t('boardSettings.loadError')}{' '}
        <button type="button" onClick={() => setRevision((value) => value + 1)}>{t('people.retry')}</button>
      </p>}
      {!settings && !loadError && <p role="status">{t('boardSettings.loading')}</p>}
      {settings && (settings.boards.length ? (
        <ul className="settings-list board-settings-list">
          {settings.boards.map(({ id, path, task_count }) => (
            <li key={id}>
              <div>
                <strong>{id}</strong>
                {id === settings.default_board && <span className="settings-meta">{' · '}{t('boardSettings.default')}</span>}
                <p><code>{path}</code></p>
              </div>
              <span className="settings-meta">{t(task_count === 1 ? 'boardSettings.taskCount.one' : 'boardSettings.taskCount.other', { count: task_count })}</span>
              {canEdit && <ActionMenu className="icon-button" label={t('boardSettings.actions', { id })}
                groups={[{ actions: [
                  { label: t('boardSettings.rename'), run: (trigger) => setAction({ kind: 'rename', id, trigger, version: settings.version }) },
                  { label: t('boardSettings.changeFolder'), run: (trigger) => setAction({ kind: 'folder', id, path, trigger, version: settings.version }) },
                  { label: t('boardSettings.remove'), danger: true, run: (trigger) => setAction({ kind: 'remove', id, trigger, version: settings.version }) },
                ] }]}>
                <MoreIcon />
              </ActionMenu>}
            </li>
          ))}
        </ul>
      ) : <p>{t('boardSettings.empty')}</p>)}
      {action?.kind === 'import' && <BoardImportDialog trigger={action.trigger} version={action.version}
        disabled={!canEdit} onClose={() => setAction(undefined)}
        onChanged={() => { onChanged(); setRevision((value) => value + 1) }} />}
      {action && action.kind !== 'import' && <EditorDialog trigger={action.trigger} title={label} submitLabel={label} danger={removing}
        pendingLabel={t(removing ? 'common.deleting' : 'common.saving')}
        description={action.kind === 'remove' ? t('boardSettings.confirmRemove', { id: action.id })
          : changingFolder ? t('boardSettings.changeFolderHelp') : undefined}
        submitDisabled={!canEdit}
        afterSubmitFocus={action.kind === 'rename' || removing ? () => addButton.current : undefined}
        onSubmit={submit} onClose={() => setAction(undefined)}>
        {!removing && !changingFolder && (
          <Field label={t('boardSettings.id')}>
            {(controlId) => <input id={controlId} name="id" required spellCheck={false} autoComplete="off" maxLength={60}
              pattern={'[A-Za-z0-9][A-Za-z0-9_\\-]*'} title={t('boardSettings.idFormat')}
              defaultValue={action.kind === 'rename' ? action.id : undefined} data-initial-focus />}
          </Field>
        )}
        {(adding || changingFolder) && <Field label={t('boardSettings.folder')}>
          {(controlId) => <input id={controlId} name="path" required spellCheck={false} autoComplete="off"
            defaultValue={action.kind === 'folder' ? action.path : undefined} data-initial-focus={changingFolder || undefined} />}
        </Field>}
      </EditorDialog>}
    </section>
  )
}
