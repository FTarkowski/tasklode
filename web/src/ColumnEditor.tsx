import { useId, useState } from 'react'
import Field from './Field.tsx'
import { createStatus, statusColors, updateStatus } from './api.ts'
import type { BoardColumn, StatusPatch } from './api.ts'
import EditorDialog from './EditorDialog.tsx'
import { t } from './i18n/index.ts'

export type Color = BoardColumn['color']
type HexColor = `#${string}`

function isCustomColor(color: Color): color is HexColor {
  return color?.startsWith('#') ?? false
}

const colorLabels = {
  gray: t('column.color.gray'),
  blue: t('column.color.blue'),
  green: t('column.color.green'),
  yellow: t('column.color.yellow'),
  orange: t('column.color.orange'),
  red: t('column.color.red'),
  pink: t('column.color.pink'),
  purple: t('column.color.purple'),
}

export function ColorOptions({ color, onChange, defaultLabel }: {
  color: Color
  onChange: (color: Color) => void
  defaultLabel?: string
}) {
  const name = useId()
  const [customColor, setCustomColor] = useState<HexColor>(isCustomColor(color) ? color : '#808080')
  const custom = isCustomColor(color)

  return (
    <fieldset>
      <legend>{t('column.color.label')}</legend>
      <div className="color-options">
        {statusColors.map((option) => (
          <label key={option} title={colorLabels[option]}>
            <input className="visually-hidden" name={name} type="radio" checked={color === option} onChange={() => onChange(option)} />
            <span className="color-option">
              <span className="swatch" style={{ backgroundColor: `var(--color-${option})` }} aria-hidden="true" />
              <span className="visually-hidden">{colorLabels[option]}</span>
            </span>
          </label>
        ))}
      </div>
      <div className="color-options">
        <label>
          <input className="visually-hidden" name={name} type="radio" checked={custom} onChange={() => onChange(customColor)} />
          <span className="color-option">{t('column.color.custom')}</span>
        </label>
        {custom && (
          <input type="color" aria-label={t('column.color.customLabel')} value={color} onChange={(event) => {
            const value = event.target.value as HexColor
            setCustomColor(value)
            onChange(value)
          }} />
        )}
        <label>
          <input className="visually-hidden" name={name} type="radio" checked={color === null} onChange={() => onChange(null)} />
          <span className="color-option">{defaultLabel ?? t('common.none')}</span>
        </label>
      </div>
    </fieldset>
  )
}

function slug(name: string) {
  return name.normalize('NFKD').replace(/\p{M}/gu, '').toLowerCase().replace(/[^a-z0-9]+/g, '-').replace(/^-|-$/g, '')
}

export default function ColumnEditor({
  board, column, trigger, onSaved, onClose,
}: {
  board: string
  column?: BoardColumn
  trigger: HTMLButtonElement
  onSaved: () => void
  onClose: () => void
}) {
  const [name, setName] = useState(column?.name ?? '')
  const [customId, setCustomId] = useState<string>()
  const [color, setColor] = useState<Color>(column?.color ?? null)

  async function save(data: FormData) {
    if (!name.trim()) throw new Error(t('column.nameRequired'))

    const description = String(data.get('description'))
    const limitInput = String(data.get('limit'))
    const limit = limitInput === '' ? null : Number(limitInput)
    if (limit !== null && (!Number.isSafeInteger(limit) || limit < 1)) {
      throw new Error(t('column.invalidLimit'))
    }
    const daysInput = String(data.get('auto_archive_days'))
    const days = daysInput === '' ? null : Number(daysInput)
    if (days !== null && (!Number.isSafeInteger(days) || days < 1)) {
      throw new Error(t('column.invalidAutoArchive'))
    }

    if (!column) {
      await createStatus(board, { id: customId ?? slug(name), name: name.trim(), color, description: description.trim() || null, limit, auto_archive_days: days })
    } else {
      const patch: StatusPatch = {}
      if (name !== column.name) patch.name = name
      if (color !== column.color) patch.color = color
      if (description !== (column.description ?? '')) patch.description = description.trim() ? description : null
      if (limit !== column.limit) patch.limit = limit
      if (days !== (column.auto_archive_days ?? null)) patch.auto_archive_days = days

      if (Object.keys(patch).length === 0) return
      await updateStatus(board, column.id, patch)
    }

    onSaved()
  }

  return (
    <EditorDialog
      trigger={trigger}
      title={column ? t('column.edit') : t('column.add')}
      submitLabel={column ? t('common.save') : t('column.add')}
      pendingLabel={column ? t('common.saving') : t('common.adding')}
      onSubmit={save}
      onClose={onClose}
    >
      <Field label={t('column.name')}>
        {(controlId) => <input id={controlId} data-initial-focus required value={name} onChange={(event) => setName(event.target.value)} />}
      </Field>
      {!column && (
        <Field label={t('column.id')}>
          {(controlId) => <input
            id={controlId}
            required
            spellCheck={false}
            pattern="[a-z0-9][a-z0-9\-]*"
            title={t('column.idHint')}
            value={customId ?? slug(name)}
            onChange={(event) => setCustomId(event.target.value)}
          />}
        </Field>
      )}
      <ColorOptions color={color} onChange={setColor} />
      <Field label={t('column.limit')}>
        {(controlId) => <input id={controlId} name="limit" type="number" min={1} step={1} placeholder={t('column.noLimit')} defaultValue={column?.limit ?? ''} />}
      </Field>
      <Field label={t('column.autoArchive')}>
        {(controlId) => <input id={controlId} name="auto_archive_days" type="number" min={1} step={1} placeholder={t('column.autoArchiveOff')} defaultValue={column?.auto_archive_days ?? ''} title={t('column.autoArchiveHint')} />}
      </Field>
      <Field label={t('field.description')}>
        {(controlId) => <textarea id={controlId} name="description" rows={3} defaultValue={column?.description ?? ''} />}
      </Field>
    </EditorDialog>
  )
}
