import { useState } from 'react'
import Field from './Field.tsx'
import { importBoard } from './api.ts'
import type { BoardImportPreview } from './api.ts'
import EditorDialog from './EditorDialog.tsx'
import { t } from './i18n/index.ts'

export default function BoardImportDialog({ trigger, version, disabled, onChanged, onClose }: {
  trigger: HTMLButtonElement
  version: string
  disabled: boolean
  onChanged: () => void
  onClose: () => void
}) {
  const [preview, setPreview] = useState<BoardImportPreview>()
  const [format, setFormat] = useState('')
  const canMark = !['github', 'backlog-md'].includes(preview?.format ?? format)
  const [loading, setLoading] = useState(false)
  const [error, setError] = useState('')

  async function loadPreview(form: HTMLFormElement) {
    if (!form.reportValidity() || loading || disabled) return
    const data = new FormData(form)
    setLoading(true)
    setError('')
    setPreview(undefined)
    try {
      setPreview(await importBoard(data, version))
    } catch (failure) {
      setError(failure instanceof Error ? failure.message : t('request.incomplete'))
    } finally {
      setLoading(false)
    }
  }

  return <EditorDialog trigger={trigger} title={t('boardSettings.import')}
    submitLabel={t('boardSettings.importConfirm')} pendingLabel={t('common.saving')}
    submitDisabled={disabled || loading || !preview}
    onClose={onClose} onSubmit={async (data) => {
      if (!preview) return
      await importBoard(data, version, preview)
      onChanged()
    }}>
    <fieldset className="editor-content" disabled={disabled || loading} onChange={() => { setPreview(undefined); setError('') }}>
      <Field label={t('boardSettings.importPath')}>
        {(controlId) => <input id={controlId} name="path" required autoComplete="off" spellCheck={false} data-initial-focus />}
      </Field>
      <Field label={t('boardSettings.importFormat')}>
        {(controlId) => <select id={controlId} name="format" defaultValue="" onChange={event => setFormat(event.target.value)}>
          <option value="">{t('boardSettings.importAuto')}</option>
          <option value="gfm">{t('boardSettings.format.gfm')}</option>
          <option value="csv">{t('boardSettings.format.csv')}</option>
          <option value="yaml">{t('boardSettings.format.yaml')}</option>
          <option value="todotxt">{t('boardSettings.format.todotxt')}</option>
          <option value="github">{t('boardSettings.format.github')}</option>
          <option value="backlog-md">{t('boardSettings.format.backlog-md')}</option>
        </select>}
      </Field>
      <Field label={t('boardSettings.id')}>
        {(controlId) => <input id={controlId} name="id" placeholder={preview?.id ?? t('boardSettings.importDefaultId')}
          maxLength={60} pattern={'[A-Za-z0-9][A-Za-z0-9_\\-]*'} autoComplete="off" spellCheck={false} />}
      </Field>
      <label hidden={!canMark}>
        <input type="checkbox" name="mark_migrated" disabled={!canMark} defaultChecked /> {t('boardSettings.markMigrated')}
      </label>
    </fieldset>
    <button type="button" disabled={disabled || loading} onClick={(event) => {
      if (event.currentTarget.form) void loadPreview(event.currentTarget.form)
    }}>
      {t(loading ? 'boardSettings.importPreviewing' : 'boardSettings.importPreview')}
    </button>
    {error && <p className="editor-error" role="alert">{error}</p>}
    {preview && <div role="status">
      <p>{t('boardSettings.importCounts', {
        id: preview.id, format: preview.format, skipped: preview.skipped, problems: preview.problems,
        count: Object.values(preview.columns).reduce((sum, count) => sum + count, 0),
      })}</p>
      <ul>{Object.entries(preview.columns).map(([column, count]) => <li key={column}>{column} ({count})</li>)}</ul>
      {preview.warnings.map(({ line, reason }, index) => <p key={index}>
        {t('boardSettings.importWarning', { line, reason })}
      </p>)}
    </div>}
  </EditorDialog>
}
