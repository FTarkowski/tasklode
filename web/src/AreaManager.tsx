import { useState } from 'react'
import { addArea, changeArea } from './api.ts'
import EditorDialog from './EditorDialog.tsx'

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
      title={deleting ? 'Delete area?' : action ? 'Rename area' : 'Manage areas'}
      description={action && (deleting
        ? `Remove “${action.name}” from all tasks, including archived tasks?`
        : `Rename “${action.name}” on all tasks, including archived tasks.`)}
      submitLabel={deleting ? 'Delete area' : action ? 'Rename area' : 'Add area'}
      pendingLabel={deleting ? 'Deleting…' : action ? 'Renaming…' : 'Adding…'}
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
        <ul className="area-list" aria-label="Available areas">
          {areas.map((name) => (
            <li key={name}>
              <span>{name}</span>
              <button type="button" aria-label={`Rename ${name}`} onClick={() => setAction({ kind: 'rename', name })}>Rename</button>
              <button type="button" className="danger-action" aria-label={`Delete ${name}`}
                onClick={() => setAction({ kind: 'delete', name })}>Delete</button>
            </li>
          ))}
        </ul>
      ) : <p>No areas yet.</p>)}
      {!deleting && (
        <label className="editor-field">
          Area name
          <input data-initial-focus name="name" required maxLength={60} defaultValue={action?.name} />
        </label>
      )}
    </EditorDialog>
  )
}
