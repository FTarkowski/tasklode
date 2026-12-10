import { useId, useLayoutEffect, useRef, useState } from 'react'
import type { FormEvent } from 'react'
import { statusColors, updateStatus } from './api.ts'
import type { BoardColumn, StatusPatch } from './api.ts'
import { EditIcon } from './icons.tsx'

type HexColor = `#${string}`
type ColorChoice = (typeof statusColors)[number] | 'custom' | 'none'

function isCustomColor(color: NonNullable<BoardColumn['color']>): color is HexColor {
  return color.startsWith('#')
}

function columnDraft(column: BoardColumn) {
  let choice: ColorChoice = 'none'
  let customColor: HexColor = '#808080'
  if (column.color !== null) {
    if (isCustomColor(column.color)) {
      choice = 'custom'
      customColor = column.color
    } else {
      choice = column.color
    }
  }
  return { name: column.name, description: column.description ?? '', choice, customColor }
}

export default function ColumnEditor({ column, onSaved }: { column: BoardColumn; onSaved: () => void }) {
  const [draft, setDraft] = useState(() => columnDraft(column))
  const [open, setOpen] = useState(false)
  const [saving, setSaving] = useState(false)
  const [error, setError] = useState<string>()
  const triggerRef = useRef<HTMLButtonElement>(null)
  const dialogRef = useRef<HTMLDialogElement>(null)
  const nameRef = useRef<HTMLInputElement>(null)
  const headingId = useId()

  useLayoutEffect(() => {
    const dialog = dialogRef.current
    const trigger = triggerRef.current
    if (!open || !dialog || !trigger) return

    const reposition = () => {
      const { bottom, right } = trigger.getBoundingClientRect()
      dialog.style.setProperty('--editor-top', `${Math.ceil(bottom) + 4}px`)
      dialog.style.setProperty('--editor-right', `${Math.round(right)}px`)
    }

    reposition()
    dialog.showModal()
    nameRef.current?.focus()
    window.addEventListener('resize', reposition)
    return () => window.removeEventListener('resize', reposition)
  }, [open])

  function chooseColor(choice: ColorChoice) {
    setDraft((current) => ({ ...current, choice }))
  }

  async function save(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    if (saving) return

    let color: BoardColumn['color'] = null
    if (draft.choice === 'custom') color = draft.customColor
    else if (draft.choice !== 'none') color = draft.choice

    const patch: StatusPatch = {}
    if (draft.name !== column.name) patch.name = draft.name
    if (color !== column.color) patch.color = color
    if (draft.description !== (column.description ?? '')) {
      patch.description = draft.description.trim() ? draft.description : null
    }

    if (Object.keys(patch).length === 0) {
      dialogRef.current?.close()
      return
    }

    setSaving(true)
    setError(undefined)
    try {
      await updateStatus(column.id, patch)
      dialogRef.current?.close()
      onSaved()
    } catch (failure) {
      setError(failure instanceof Error ? failure.message : 'Could not save column.')
    } finally {
      setSaving(false)
    }
  }

  return (
    <>
      <button
        ref={triggerRef}
        className="icon-button edit-column"
        type="button"
        aria-label={`Edit ${column.name} column`}
        title={`Edit ${column.name} column`}
        aria-haspopup="dialog"
        onClick={() => {
          if (!saving) {
            setDraft(columnDraft(column))
            setError(undefined)
          }
          setOpen(true)
        }}
      >
        <EditIcon />
      </button>
      <dialog
        ref={dialogRef}
        className="column-editor"
        aria-labelledby={headingId}
        onClose={() => {
          setOpen(false)
          triggerRef.current?.focus({ preventScroll: true })
        }}
      >
        <form onSubmit={save}>
          <h2 id={headingId}>Edit column</h2>
          <label className="editor-field">
            Name
            <input ref={nameRef} required readOnly={saving} value={draft.name} onChange={(event) => {
              setDraft({ ...draft, name: event.target.value })
            }} />
          </label>
          <fieldset disabled={saving}>
            <legend>Color</legend>
            <div className="color-options">
              {statusColors.map((color) => (
                <label key={color} title={color[0].toUpperCase() + color.slice(1)}>
                  <input className="visually-hidden" name="column-color" type="radio" checked={draft.choice === color} onChange={() => chooseColor(color)} />
                  <span className="color-option">
                    <span className="swatch" style={{ backgroundColor: `var(--color-${color})` }} aria-hidden="true" />
                    <span className="visually-hidden">{color}</span>
                  </span>
                </label>
              ))}
            </div>
            <div className="color-options">
              <label>
                <input className="visually-hidden" name="column-color" type="radio" checked={draft.choice === 'custom'} onChange={() => chooseColor('custom')} />
                <span className="color-option">Custom</span>
              </label>
              {draft.choice === 'custom' && (
                <input type="color" aria-label="Custom color" value={draft.customColor} onChange={(event) => {
                  setDraft({ ...draft, customColor: event.target.value as HexColor })
                }} />
              )}
              <label>
                <input className="visually-hidden" name="column-color" type="radio" checked={draft.choice === 'none'} onChange={() => chooseColor('none')} />
                <span className="color-option">None</span>
              </label>
            </div>
          </fieldset>
          <label className="editor-field">
            Description
            <textarea rows={3} readOnly={saving} value={draft.description} onChange={(event) => {
              setDraft({ ...draft, description: event.target.value })
            }} />
          </label>
          {error && <p className="editor-error" role="alert">{error}</p>}
          <div className="editor-actions">
            <button type="button" onClick={() => dialogRef.current?.close()}>Cancel</button>
            <button className="save-column" type="submit" disabled={saving}>{saving ? 'Saving…' : 'Save'}</button>
          </div>
        </form>
      </dialog>
    </>
  )
}
