import { useState } from 'react'
import { addArea, changeArea } from './api.ts'
import EditorDialog from './EditorDialog.tsx'
import { t } from './i18n/index.ts'

export default function AreaManager({ trigger, areas, onClose, onSaved }: {
  trigger: HTMLButtonElement
  areas: string[]
  onClose: () => void
  onSaved: (areas: string[], change?: { name: string; replacement: string | null }) => void
}) {
  const [action, setAction] = useState<{ kind: 'rename' | 'delete'; name: string }>()
  const deleting = action?.kind === 'delete'

  return (
    <EditorDialog key={action?.kind ?? 'manage'} trigger={trigger}
      title={deleting ? t('area.deleteTitle') : action ? t('area.rename') : t('area.manage')}
      description={action && (deleting
        ? t('area.confirmDelete', { name: action.name })
        : t('area.confirmRename', { name: action.name }))}
      submitLabel={deleting ? t('area.delete') : action ? t('area.rename') : t('area.add')}
      pendingLabel={deleting ? t('common.deleting') : action ? t('area.renaming') : t('common.adding')}
      danger={deleting}
      onClose={action ? () => setAction(undefined) : onClose}
      onSubmit={async (data) => {
        const name = String(data.get('name') ?? '').trim()
        if (!action) {
          onSaved(await addArea(name))
          return
        }
        const replacement = deleting ? null : name
        onSaved(await changeArea(action.name, replacement), { name: action.name, replacement })
      }}
    >
      {!action && (areas.length ? (
        <ul className="area-list" aria-label={t('area.available')}>
          {areas.map((name) => (
            <li key={name}>
              <span>{name}</span>
              <button type="button" aria-label={t('area.renameNamed', { name })} onClick={() => setAction({ kind: 'rename', name })}>{t('common.rename')}</button>
              <button type="button" className="danger-action" aria-label={t('area.deleteNamed', { name })}
                onClick={() => setAction({ kind: 'delete', name })}>{t('common.delete')}</button>
            </li>
          ))}
        </ul>
      ) : <p>{t('area.empty')}</p>)}
      {!deleting && (
        <label className="editor-field">
          {t('area.name')}
          <input data-initial-focus name="name" required maxLength={60} defaultValue={action?.name} />
        </label>
      )}
    </EditorDialog>
  )
}
