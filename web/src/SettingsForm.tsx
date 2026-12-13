import { useLayoutEffect, useRef, useState } from 'react'
import type { FormEvent, ReactNode } from 'react'
import { t } from './i18n/index.ts'

export default function SettingsForm({ title, children, description, submitLabel, disabled, submitDisabled, danger, onSubmit, onClose }: {
  title: string
  children?: ReactNode
  description?: string
  submitLabel?: string
  disabled?: boolean
  submitDisabled?: boolean
  danger?: boolean
  onSubmit: (data: FormData) => Promise<void>
  onClose: () => void
}) {
  const [saving, setSaving] = useState(false)
  const [error, setError] = useState('')
  const formRef = useRef<HTMLFormElement>(null)

  useLayoutEffect(() => {
    const form = formRef.current
    const initial = form?.querySelector<HTMLElement>('input:enabled, select:enabled, textarea:enabled')
      ?? form?.querySelector<HTMLElement>('button:enabled')
    initial?.focus()
  }, [])

  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    if (saving || disabled || submitDisabled) return
    const data = new FormData(event.currentTarget)
    setSaving(true)
    setError('')
    try {
      await onSubmit(data)
      onClose()
    } catch (failure) {
      setError(failure instanceof Error ? failure.message : t('request.incomplete'))
    } finally {
      setSaving(false)
    }
  }

  return (
    <form ref={formRef} className="settings-form" onSubmit={submit}>
      <h3>{title}</h3>
      {description && <p>{description}</p>}
      <fieldset disabled={disabled || saving}>{children}</fieldset>
      {error && <p className="editor-error" role="alert">{error}</p>}
      <div className="editor-actions">
        <button type="button" disabled={saving} onClick={onClose}>{t('common.cancel')}</button>
        <button type="submit" className={danger ? 'danger-action' : 'save-column'} disabled={disabled || saving || submitDisabled}>
          {saving ? t('common.saving') : submitLabel ?? t('common.save')}
        </button>
      </div>
    </form>
  )
}
