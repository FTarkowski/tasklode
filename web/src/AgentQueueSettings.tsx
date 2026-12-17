import { useLayoutEffect, useRef, useState } from 'react'
import Field from './Field.tsx'
import { RequestError, updateAgentQueue } from './api.ts'
import type { Board, BoardColumn } from './api.ts'
import { ChevronDownIcon } from './icons.tsx'
import { t } from './i18n/index.ts'
import MarkPicker from './MarkPicker.tsx'
import SettingsForm from './SettingsForm.tsx'
import StatusMark from './StatusMark.tsx'
import { moveField } from './viewFields.ts'

function mark(column: BoardColumn) {
  return <StatusMark name={column.name} color={column.color} />
}

export default function AgentQueueSettings({ board, disabled, onSaved }: {
  board: Board; disabled: boolean; onSaved: () => void
}) {
  const [snapshot, setSnapshot] = useState<Board>()
  const { columns, status } = board.agent_queue
  const handoff = board.columns.find((column) => column.id === status)
  return (
    <section className="settings-group">
      <div className="settings-group-header">
        <h3>{t('agentQueue.heading')}</h3>
        <button type="button" disabled={disabled || Boolean(snapshot)}
          onClick={() => setSnapshot(board)}>{t('card.menu.edit')}</button>
      </div>
      <dl className="settings-facts">
        <dt>{t('agentQueue.nextColumns')}</dt>
        <dd>
          {columns === null ? t('agentQueue.nextDefault') : columns.length === 0 ? t('agentQueue.noColumns') : (
            <ol className="settings-order">
              {columns.map((id) => {
                const column = board.columns.find((column) => column.id === id)!
                return <li key={id}>{mark(column)}</li>
              })}
            </ol>
          )}
        </dd>
        <dt>{t('agentQueue.respectBlockedBy')}</dt>
        <dd>{t(board.agent_queue.respect_blocked_by ? 'agentQueue.skipBlocked' : 'agentQueue.includeBlocked')}</dd>
        <dt>{t('agentQueue.handoffStatus')}</dt>
        <dd>{handoff ? mark(handoff) : t('agentQueue.handoffDefault')}</dd>
      </dl>
      {snapshot && <QueueEditor board={snapshot} disabled={disabled} onSaved={onSaved}
        onClose={() => setSnapshot(undefined)} />}
    </section>
  )
}

function QueueEditor({ board, disabled, onSaved, onClose }: {
  board: Board; disabled: boolean; onSaved: () => void; onClose: () => void
}) {
  const [columns, setColumns] = useState(board.agent_queue.columns)
  const [status, setStatus] = useState(board.agent_queue.status)
  const [respectBlockedBy, setRespectBlockedBy] = useState(board.agent_queue.respect_blocked_by)
  const restoreFocus = useRef<HTMLElement | null>(null)
  const ordered = (columns ?? []).map((id) => board.columns.find((column) => column.id === id)!)
  const available = board.columns.filter((column) => !columns?.includes(column.id))
  const handoffDefault = t('agentQueue.handoffDefault')

  useLayoutEffect(() => {
    restoreFocus.current?.focus({ preventScroll: true })
    restoreFocus.current?.scrollIntoView({ block: 'nearest' })
    restoreFocus.current = null
  }, [columns])

  return (
    <SettingsForm title={t('agentQueue.edit')} disabled={disabled} onClose={onClose}
      onSubmit={async () => {
        try {
          await updateAgentQueue(board.id, board.config_version, { columns, status, respect_blocked_by: respectBlockedBy })
        } catch (failure) {
          if (failure instanceof RequestError && failure.status === 409) {
            throw new Error(t('agentQueue.conflict'))
          }
          throw failure
        }
        onSaved()
      }}>
      <fieldset className="editor-field">
        <legend>{t('agentQueue.nextColumns')}</legend>
        <div className="view-field">
          <label>
            <input type="checkbox" checked={columns === null} onChange={(event) => {
              setColumns(event.currentTarget.checked ? null : [])
            }} />
            {t('agentQueue.useNextDefault')}
          </label>
        </div>
        {columns !== null && <>
          <p>{t('agentQueue.nextHelp')}</p>
          {[...ordered, ...available].map((column, index) => {
            const included = index < columns.length
            return (
              <div className="view-field" key={column.id}>
                <label>
                  <input type="checkbox" checked={included} onChange={(event) => {
                    restoreFocus.current = event.currentTarget
                    setColumns(included ? columns.filter((id) => id !== column.id) : [...columns, column.id])
                  }} />
                  {mark(column)}
                </label>
                {included && ([-1, 1] as const).map((step) => {
                  const atEdge = index + step < 0 || index + step >= columns.length
                  const label = t(step === -1 ? 'agentQueue.moveUp' : 'agentQueue.moveDown', { name: column.name })
                  return (
                    <button key={step} type="button" className="icon-button view-field-move" data-up={step === -1}
                      aria-disabled={atEdge || undefined} aria-label={label} title={label}
                      onClick={(event) => {
                        if (atEdge) return
                        restoreFocus.current = event.currentTarget
                        setColumns(moveField(columns, index, step))
                      }}>
                      <ChevronDownIcon />
                    </button>
                  )
                })}
              </div>
            )
          })}
        </>}
      </fieldset>
      <Field className="settings-option" label={t('agentQueue.skipBlocked')}>
        {(controlId) => <input id={controlId} type="checkbox" checked={respectBlockedBy}
          onChange={(event) => setRespectBlockedBy(event.target.checked)} />}
      </Field>
      <Field label={t('agentQueue.handoffStatus')}>
        {(controlId) => <MarkPicker triggerId={controlId} label={t('agentQueue.handoffStatus')}
          value={status === null ? '' : `status:${status}`}
          onChange={(value) => setStatus(value === '' ? null : value.slice('status:'.length))}
          options={[
            { value: '', label: handoffDefault, mark: handoffDefault },
            ...board.columns.map((column) => ({ value: `status:${column.id}`, label: column.name, mark: mark(column) })),
          ]} />}
      </Field>
    </SettingsForm>
  )
}
