import { useState } from 'react'
import {
  addPriority, deleteStatus, movePriority, moveStatus, removePriority, renamePriority, updateBoardOverride, updateIdPrefix, updateProjectName,
} from './api.ts'
import Field from './Field.tsx'
import type { Board, BoardColumn, BoardSettingsGroup } from './api.ts'
import AgentQueueSettings from './AgentQueueSettings.tsx'
import AreaManager from './AreaManager.tsx'
import ActionMenu from './ActionMenu.tsx'
import ColumnEditor, { ColorOptions } from './ColumnEditor.tsx'
import type { Color } from './ColumnEditor.tsx'
import EditorDialog from './EditorDialog.tsx'
import { MoreIcon } from './icons.tsx'
import PriorityMark from './PriorityMark.tsx'
import SettingsForm from './SettingsForm.tsx'
import StatusMark from './StatusMark.tsx'
import { t } from './i18n/index.ts'

type ColumnAction = { trigger: HTMLButtonElement; column?: BoardColumn; remove?: boolean }
type PriorityAction = { kind: 'add' } | { kind: 'edit' | 'remove'; name: string }

const groups = [
  { id: 'areas', label: 'area.manage', keys: ['areas'] },
  { id: 'columns', label: 'settings.columns', keys: ['statuses', 'done_statuses'] },
  { id: 'priorities', label: 'settings.priorities', keys: ['priorities'] },
  { id: 'agent_queue', label: 'agentQueue.heading', keys: ['next', 'handoff', 'respect_blocked_by'] },
] as const satisfies readonly { id: BoardSettingsGroup; label: string; keys: readonly string[] }[]

export function ProjectNameSettings({ name, folder, disabled, onSaved }: {
  name: string | null
  folder: string | null
  disabled: boolean
  onSaved: () => void
}) {
  const [editing, setEditing] = useState(false)
  return (
    <section className="settings-group">
      <div className="settings-group-header">
        <h3>{t('settings.projectName')}</h3>
        <button type="button" disabled={disabled}
          onClick={() => setEditing(true)}>{t('card.menu.edit')}</button>
      </div>
      <p>{name ?? folder}</p>
      {editing && <SettingsForm title={t('settings.editProjectName')} disabled={disabled}
        description={t('settings.projectNameHelp')} onClose={() => setEditing(false)}
        onSubmit={async (data) => {
          await updateProjectName(String(data.get('name')))
          onSaved()
        }}>
        <Field label={t('settings.projectName')}>
          {(id) => <input id={id} name="name" defaultValue={name ?? ''} placeholder={folder ?? undefined} />}
        </Field>
      </SettingsForm>}
    </section>
  )
}

export default function BoardSettings({ board, disabled, onSaved }: {
  board: Board
  disabled: boolean
  onSaved: () => void
}) {
  const [columnAction, setColumnAction] = useState<ColumnAction>()
  const [priorityAction, setPriorityAction] = useState<PriorityAction>()
  const [error, setError] = useState('')
  const [busy, setBusy] = useState(false)
  const [editingPrefix, setEditingPrefix] = useState(false)

  async function reorder(run: () => Promise<void>) {
    if (busy) return
    setBusy(true)
    setError('')
    try {
      await run()
      onSaved()
    } catch (failure) {
      setError(failure instanceof Error ? failure.message : t('request.incomplete'))
    } finally {
      setBusy(false)
    }
  }

  const sharedDisabled = disabled || busy
  return (
    <>
      {error && <p className="editor-error" role="alert">{error}</p>}
      <section className="settings-group">
        <h3>{t('settings.boardOverrides')}</h3>
        {groups.map(({ id, label, keys }) => (
          <Field className="settings-option" key={id} label={t(label)}>
            {(controlId) => <select id={controlId} disabled={sharedDisabled}
              value={keys.some((key) => board.overrides.includes(key)) ? 'custom' : 'defaults'}
              onChange={(event) => {
                const customize = event.currentTarget.value === 'custom'
                void reorder(() => updateBoardOverride(board.id, board.config_version, id, customize))
              }}>
              <option value="defaults">{t('settings.useRepositoryDefaults')}</option>
              <option value="custom">{t('settings.customizeBoard')}</option>
            </select>}
          </Field>
        ))}
      </section>
      <section className="settings-group">
        <div className="settings-group-header">
          <h3>{t('settings.columns')}</h3>
          <button type="button" disabled={sharedDisabled}
            onClick={(event) => setColumnAction({ trigger: event.currentTarget })}>{t('column.add')}</button>
        </div>
        <ul className="settings-list">
          {board.columns.map((column, index) => (
            <li key={column.id}>
              <div>
                <StatusMark name={column.name} color={column.color} />
                {column.description && <p>{column.description}</p>}
              </div>
              {column.limit !== null && <span className="settings-meta">{t('settings.limitValue', { limit: column.limit })}</span>}
              {column.auto_archive_days && <span className="settings-meta">{t('settings.autoArchiveValue', { days: column.auto_archive_days })}</span>}
              {!disabled && <ActionMenu className="icon-button" label={t('column.menu.forColumn', { name: column.name })}
                groups={[{ actions: [
                  { label: t('column.menu.edit'), disabled: busy, run: (trigger) => setColumnAction({ column, trigger }) },
                  { label: t('settings.moveUp'), disabled: busy || index === 0, run: () => void reorder(() => moveStatus(board.id, column.id, 'left')) },
                  { label: t('settings.moveDown'), disabled: busy || index === board.columns.length - 1, run: () => void reorder(() => moveStatus(board.id, column.id, 'right')) },
                  { label: t('column.delete'), danger: true,
                    disabled: busy || (board.columns.length < 2 && !board.overrides.includes('statuses')) || board.cards.some((card) => card.status === column.id),
                    run: (trigger) => setColumnAction({ column, trigger, remove: true }) },
                ] }]}>
                <MoreIcon />
              </ActionMenu>}
            </li>
          ))}
        </ul>
      </section>
      {columnAction && (!columnAction.remove ? <ColumnEditor board={board.id} column={columnAction.column} trigger={columnAction.trigger}
        onSaved={onSaved} onClose={() => setColumnAction(undefined)} /> : columnAction.column && (
        <EditorDialog trigger={columnAction.trigger} title={t('column.deleteTitle')} danger
          description={t('column.confirmDelete', { name: columnAction.column.name })}
          submitLabel={t('column.delete')} pendingLabel={t('common.deleting')}
          onClose={() => setColumnAction(undefined)} onSubmit={async () => {
            await deleteStatus(board.id, columnAction.column!.id)
            onSaved()
          }} />
      ))}
      <AgentQueueSettings board={board} disabled={sharedDisabled} onSaved={onSaved} />
      <section className="settings-group">
        <div className="settings-group-header">
          <h3>{t('settings.priorities')}</h3>
          <button type="button" disabled={sharedDisabled} onClick={() => setPriorityAction({ kind: 'add' })}>{t('settings.addPriority')}</button>
        </div>
        {board.priorities.length ? <ul className="settings-list">
          {board.priorities.map((name, index) => (
            <li key={name}>
              <span><PriorityMark priority={name} /></span>
              {!disabled && <ActionMenu className="icon-button" label={t('settings.priorityActions', { name })}
                groups={[{ actions: [
                  { label: t('settings.editPriority'), disabled: busy, run: () => setPriorityAction({ kind: 'edit', name }) },
                  { label: t('settings.moveUp'), disabled: busy || index === 0, run: () => void reorder(() => movePriority(board.id, name, 'left')) },
                  { label: t('settings.moveDown'), disabled: busy || index === board.priorities.length - 1, run: () => void reorder(() => movePriority(board.id, name, 'right')) },
                  { label: t('settings.removePriority'), danger: true, disabled: busy, run: () => setPriorityAction({ kind: 'remove', name }) },
                ] }]}>
                <MoreIcon />
              </ActionMenu>}
            </li>
          ))}
        </ul> : <p>{t('settings.noPriorities')}</p>}
        {priorityAction && (
          <PriorityEditor key={JSON.stringify(priorityAction)} action={priorityAction} board={board}
            disabled={sharedDisabled} onSaved={onSaved} onClose={() => setPriorityAction(undefined)} />
        )}
      </section>
      <section className="settings-group">
        <h3>{t('settings.fieldMapping')}</h3>
        <p>{t('settings.fieldMappingHelp')}</p>
        <ul className="settings-list field-mapping">
          {Object.entries(board.fields).map(([field, key]) => (
            <li key={field}><code>{field}</code><code>{key}</code></li>
          ))}
        </ul>
      </section>
      <AreaManager board={board.id} areas={board.areas ?? []} disabled={sharedDisabled} onSaved={onSaved} />
      <section className="settings-group">
        <div className="settings-group-header">
          <h3>{t('settings.idPrefix')}</h3>
          <button type="button" disabled={sharedDisabled}
            onClick={() => setEditingPrefix(true)}>{t('card.menu.edit')}</button>
        </div>
        <p><code>{board.id_prefix}</code></p>
        <p>{t('settings.prefixHelp')}</p>
        {editingPrefix && (
          <SettingsForm title={t('settings.editPrefix')} disabled={sharedDisabled} onClose={() => setEditingPrefix(false)}
            onSubmit={async (data) => {
              await updateIdPrefix(String(data.get('prefix')))
              onSaved()
            }}>
            <Field label={t('settings.idPrefix')}>
              {(controlId) => <input id={controlId} name="prefix" required spellCheck={false} pattern="[A-Z][A-Z0-9]{0,9}" maxLength={10}
                title={t('settings.prefixFormat')} defaultValue={board.id_prefix} />}
            </Field>
          </SettingsForm>
        )}
      </section>
    </>
  )
}

function PriorityEditor({ action, board, disabled, onClose, onSaved }: {
  action: PriorityAction; board: Board; disabled: boolean; onClose: () => void; onSaved: () => void
}) {
  const name = 'name' in action ? action.name : undefined
  const [color, setColor] = useState<Color>()
  const [animate, setAnimate] = useState<boolean | null>()
  const savedColor = name && Object.hasOwn(board.priority_colors, name) ? board.priority_colors[name] : null
  const savedAnimation = name && Object.hasOwn(board.priority_animations, name) ? board.priority_animations[name] : undefined
  const animation = animate === undefined ? savedAnimation : animate
  const removing = action.kind === 'remove'
  return (
    <SettingsForm disabled={disabled} danger={removing} onClose={onClose}
      title={removing ? t('settings.removePriority') : name ? t('settings.editPriority') : t('settings.addPriority')}
      description={action.kind === 'remove' ? t('settings.clearPriority', { name: action.name }) : undefined}
      submitLabel={removing ? t('people.removeAndClear') : name ? t('common.save') : t('settings.addPriority')}
      onSubmit={async (data) => {
        const replacement = String(data.get('name') ?? '').trim()
        if (action.kind === 'remove') await removePriority(board.id, action.name)
        else if (action.kind === 'edit') await renamePriority(board.id, action.name, replacement, color, animate)
        else await addPriority(board.id, replacement, color, animate ?? undefined)
        onSaved()
      }}>
      {!removing && <>
        <Field label={t('column.name')}>
          {(controlId) => <input id={controlId} required name="name" maxLength={60} defaultValue={name} />}
        </Field>
        <ColorOptions color={color === undefined ? savedColor : color} onChange={setColor} defaultLabel={t('settings.defaultColor')} />
        <Field className="settings-option" label={t('settings.priorityAnimation')}>
          {(controlId) => <select id={controlId} value={animation == null ? 'default' : String(animation)} onChange={(event) => {
            const value = event.target.value
            setAnimate(value === 'default' ? null : value === 'true')
          }}>
            <option value="default">{t('settings.defaultAnimation')}</option>
            <option value="true">{t('settings.animationOn')}</option>
            <option value="false">{t('settings.animationOff')}</option>
          </select>}
        </Field>
      </>}
    </SettingsForm>
  )
}
