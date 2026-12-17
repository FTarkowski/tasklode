import { useState } from 'react'
import Field from './Field.tsx'
import { addArea, changeArea } from './api.ts'
import SettingsForm from './SettingsForm.tsx'
import ActionMenu from './ActionMenu.tsx'
import { MoreIcon } from './icons.tsx'
import { t } from './i18n/index.ts'

type AreaAction = { kind: 'add' } | { kind: 'rename' | 'delete'; name: string }

export default function AreaManager({ board, areas, disabled, onSaved }: {
  board: string
  areas: string[]
  disabled: boolean
  onSaved: () => void
}) {
  const [action, setAction] = useState<AreaAction>()
  const deleting = action?.kind === 'delete'
  const name = action && 'name' in action ? action.name : undefined

  return (
    <section className="settings-group">
      <div className="settings-group-header">
        <h3>{t('area.manage')}</h3>
        <button type="button" disabled={disabled} onClick={() => setAction({ kind: 'add' })}>{t('area.add')}</button>
      </div>
      {areas.length ? <ul className="settings-list" aria-label={t('area.available')}>
        {areas.map((name) => (
          <li key={name}>
            <span>{name}</span>
            {!disabled && <ActionMenu className="icon-button" label={t('area.actions', { name })}
              groups={[{ actions: [
                { label: t('area.rename'), run: () => setAction({ kind: 'rename', name }) },
                { label: t('area.delete'), danger: true, run: () => setAction({ kind: 'delete', name }) },
              ] }]}>
              <MoreIcon />
            </ActionMenu>}
          </li>
        ))}
      </ul> : <p>{t('area.empty')}</p>}
      {action && (
        <SettingsForm key={JSON.stringify([action.kind, name])}
          title={deleting ? t('area.deleteTitle') : name ? t('area.rename') : t('area.add')}
          description={name && (deleting ? t('area.confirmDelete', { name }) : t('area.confirmRename', { name }))}
          submitLabel={deleting ? t('area.delete') : name ? t('area.rename') : t('area.add')} danger={deleting}
          disabled={disabled} onClose={() => setAction(undefined)}
          onSubmit={async (data) => {
            const replacement = String(data.get('name') ?? '').trim()
            if (name) await changeArea(board, name, deleting ? null : replacement)
            else await addArea(board, replacement)
            onSaved()
          }}>
          {!deleting && <Field label={t('area.name')}>
            {(controlId) => <input id={controlId} name="name" required maxLength={60} defaultValue={name} />}
          </Field>}
        </SettingsForm>
      )}
    </section>
  )
}
