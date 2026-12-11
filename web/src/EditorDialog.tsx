import { useId, useLayoutEffect, useRef, useState } from 'react'
import type { FormEvent, ReactNode } from 'react'
import { useBackdropDismiss } from './useBackdropDismiss.ts'
import { t } from './i18n/index.ts'

export default function EditorDialog({
  trigger, title, submitLabel, pendingLabel, danger, description, children, onSubmit, onClose, afterSubmitFocus, submitDisabled,
}: {
  trigger: HTMLButtonElement
  title: string
  submitLabel: string
  pendingLabel: string
  danger?: boolean
  description?: string
  children?: ReactNode
  onSubmit: (data: FormData) => Promise<void>
  onClose: () => void
  submitDisabled?: boolean
  afterSubmitFocus?: () => HTMLElement | null
}) {
  const [saving, setSaving] = useState(false)
  const [error, setError] = useState<string>()
  const dialogRef = useRef<HTMLDialogElement>(null)
  const errorRef = useRef<HTMLParagraphElement>(null)
  const headingId = useId()
  const descriptionId = useId()

  useLayoutEffect(() => {
    const dialog = dialogRef.current
    if (!dialog) return

    const reposition = () => {
      const { bottom, right } = trigger.getBoundingClientRect()
      dialog.style.setProperty('--editor-top', `${Math.ceil(bottom) + 4}px`)
      dialog.style.setProperty('--editor-right', `${Math.round(right)}px`)
    }

    reposition()
    if (!dialog.open) {
      dialog.showModal()
      dialog.querySelector<HTMLElement>('[data-initial-focus]')?.focus()
    }
    window.addEventListener('resize', reposition)
    return () => window.removeEventListener('resize', reposition)
  }, [trigger])

  useLayoutEffect(() => {
    if (error) errorRef.current?.focus()
  }, [error])

  function close(submitted = false) {
    dialogRef.current?.close()
    const focusTarget = submitted ? afterSubmitFocus?.() ?? trigger : trigger
    focusTarget.focus({ preventScroll: true })
    onClose()
  }

  const backdropDismiss = useBackdropDismiss(() => {
    if (!saving) close()
  })

  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    event.stopPropagation()
    if (saving || submitDisabled) return

    const data = new FormData(event.currentTarget)
    setSaving(true)
    setError(undefined)
    try {
      await onSubmit(data)
      close(true)
    } catch (failure) {
      setError(failure instanceof Error ? failure.message : t('request.incomplete'))
    } finally {
      setSaving(false)
    }
  }

  return (
    <dialog
      ref={dialogRef}
      className="column-editor"
      aria-labelledby={headingId}
      aria-describedby={description ? descriptionId : undefined}
      {...backdropDismiss}
      onCancel={(event) => {
        event.preventDefault()
        event.stopPropagation()
        if (!saving) close()
      }}
    >
      <form onSubmit={submit}>
        <h2 id={headingId}>{title}</h2>
        {description && <p id={descriptionId} className="editor-description">{description}</p>}
        {children && <fieldset className="editor-content" disabled={saving}>{children}</fieldset>}
        {error && <p ref={errorRef} className="editor-error" role="alert" tabIndex={-1}>{error}</p>}
        <div className="editor-actions">
          <button type="button" disabled={saving} data-initial-focus={!children || undefined} onClick={() => close()}>{t('common.cancel')}</button>
          <button className={danger ? 'danger-action' : 'save-column'} type="submit" disabled={saving || submitDisabled}>
            {saving ? pendingLabel : submitLabel}
          </button>
        </div>
      </form>
    </dialog>
  )
}
