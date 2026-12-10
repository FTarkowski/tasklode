import { useState } from 'react'
import { createStatus, statusColors, updateStatus } from './api.ts'
import type { BoardColumn, StatusPatch } from './api.ts'
import EditorDialog from './EditorDialog.tsx'

type Color = BoardColumn['color']
type HexColor = `#${string}`

function isCustomColor(color: Color): color is HexColor {
  return color?.startsWith('#') ?? false
}

function ColorOptions({ color, onChange }: { color: Color; onChange: (color: Color) => void }) {
  const [customColor, setCustomColor] = useState<HexColor>(isCustomColor(color) ? color : '#808080')
  const custom = isCustomColor(color)

  return (
    <fieldset>
      <legend>Color</legend>
      <div className="color-options">
        {statusColors.map((option) => (
          <label key={option} title={option[0].toUpperCase() + option.slice(1)}>
            <input className="visually-hidden" name="column-color" type="radio" checked={color === option} onChange={() => onChange(option)} />
            <span className="color-option">
              <span className="swatch" style={{ backgroundColor: `var(--color-${option})` }} aria-hidden="true" />
              <span className="visually-hidden">{option}</span>
            </span>
          </label>
        ))}
      </div>
      <div className="color-options">
        <label>
          <input className="visually-hidden" name="column-color" type="radio" checked={custom} onChange={() => onChange(customColor)} />
          <span className="color-option">Custom</span>
        </label>
        {custom && (
          <input type="color" aria-label="Custom color" value={color} onChange={(event) => {
            const value = event.target.value as HexColor
            setCustomColor(value)
            onChange(value)
          }} />
        )}
        <label>
          <input className="visually-hidden" name="column-color" type="radio" checked={color === null} onChange={() => onChange(null)} />
          <span className="color-option">None</span>
        </label>
      </div>
    </fieldset>
  )
}

function slug(name: string) {
  return name.normalize('NFKD').replace(/\p{M}/gu, '').toLowerCase().replace(/[^a-z0-9]+/g, '-').replace(/^-|-$/g, '')
}

export default function ColumnEditor({
  column, trigger, onSaved, onClose,
}: {
  column?: BoardColumn
  trigger: HTMLButtonElement
  onSaved: () => void
  onClose: () => void
}) {
  const [name, setName] = useState(column?.name ?? '')
  const [customId, setCustomId] = useState<string>()
  const [color, setColor] = useState<Color>(column?.color ?? null)

  async function save(data: FormData) {
    if (!name.trim()) throw new Error('Enter a column name.')

    if (!column) {
      await createStatus({ id: customId ?? slug(name), name: name.trim(), color })
    } else {
      const description = String(data.get('description'))
      const limitInput = String(data.get('limit'))
      const limit = limitInput === '' ? null : Number(limitInput)
      if (limit !== null && (!Number.isSafeInteger(limit) || limit < 1)) {
        throw new Error('Enter a positive whole number for the limit.')
      }

      const patch: StatusPatch = {}
      if (name !== column.name) patch.name = name
      if (color !== column.color) patch.color = color
      if (description !== (column.description ?? '')) patch.description = description.trim() ? description : null
      if (limit !== column.limit) patch.limit = limit

      if (Object.keys(patch).length === 0) return
      await updateStatus(column.id, patch)
    }

    onSaved()
  }

  return (
    <EditorDialog
      trigger={trigger}
      title={column ? 'Edit column' : 'Add column'}
      submitLabel={column ? 'Save' : 'Add column'}
      pendingLabel={column ? 'Saving…' : 'Adding…'}
      onSubmit={save}
      onClose={onClose}
    >
      <label className="editor-field">
        Name
        <input data-initial-focus required value={name} onChange={(event) => setName(event.target.value)} />
      </label>
      {!column && (
        <label className="editor-field">
          ID
          <input
            required
            spellCheck={false}
            pattern="[a-z0-9][a-z0-9\-]*"
            title="Start with a lowercase letter or number. Use lowercase letters, numbers, and hyphens."
            value={customId ?? slug(name)}
            onChange={(event) => setCustomId(event.target.value)}
          />
        </label>
      )}
      <ColorOptions color={color} onChange={setColor} />
      {column && (
        <>
          <label className="editor-field">
            Limit
            <input name="limit" type="number" min={1} step={1} placeholder="No limit" defaultValue={column.limit ?? ''} />
          </label>
          <label className="editor-field">
            Description
            <textarea name="description" rows={3} defaultValue={column.description ?? ''} />
          </label>
        </>
      )}
    </EditorDialog>
  )
}
