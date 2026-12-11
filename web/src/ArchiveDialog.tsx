import { useEffect, useId, useLayoutEffect, useRef, useState } from 'react'
import { getArchivedCards, restoreTask } from './api.ts'
import type { Board, Card } from './api.ts'
import { formatUpdated, localDate } from './cardDisplay.ts'
import { createCardFilter } from './filter.ts'
import { useBackdropDismiss } from './useBackdropDismiss.ts'
import PriorityMark from './PriorityMark.tsx'
import StatusMark from './StatusMark.tsx'
import { t } from './i18n/index.ts'

export default function ArchiveDialog({ board, fingerprint, locked, focusFilter, onRestored }: {
  board: Board
  fingerprint: string | undefined
  locked: boolean
  focusFilter: () => void
  onRestored: (id: string) => void
}) {
  const [open, setOpen] = useState(false)
  const [cards, setCards] = useState<Card[]>()
  const [query, setQuery] = useState('')
  const [loadError, setLoadError] = useState<string>()
  const [restoreError, setRestoreError] = useState<string>()
  const [restoring, setRestoring] = useState<string>()
  const triggerRef = useRef<HTMLButtonElement>(null)
  const dialogRef = useRef<HTMLDialogElement>(null)
  const filterRef = useRef<HTMLInputElement>(null)
  const headingId = useId()
  const boardId = board.id
  const columns = new Map(board.columns.map((column) => [column.id, column]))
  const matches = open ? cards?.filter(createCardFilter(query, board.columns, localDate())) : undefined

  useLayoutEffect(() => {
    if (!open) return
    if (!dialogRef.current?.open) dialogRef.current?.showModal()
    filterRef.current?.focus()
  }, [open])

  useEffect(() => {
    if (!open) return
    const request = new AbortController()
    getArchivedCards(boardId, request.signal).then((next) => {
      if (request.signal.aborted) return
      setCards(next)
      setLoadError(undefined)
    }).catch((failure: unknown) => {
      if (request.signal.aborted) return
      setLoadError(failure instanceof Error ? failure.message : t('request.incomplete'))
    })
    return () => request.abort()
  }, [boardId, fingerprint, open])

  function close(restoredId?: string) {
    dialogRef.current?.close()
    setOpen(false)
    if (restoredId) onRestored(restoredId)
    if (restoredId || !board.archived_count) focusFilter()
    else triggerRef.current?.focus({ preventScroll: true })
  }

  const backdropDismiss = useBackdropDismiss(() => {
    if (!restoring) close()
  })

  async function restore(id: string) {
    if (locked || restoring) return
    setRestoring(id)
    setRestoreError(undefined)
    try {
      await restoreTask(boardId, id)
      close(id)
    } catch (failure) {
      setRestoreError(failure instanceof Error ? failure.message : t('request.incomplete'))
    } finally {
      setRestoring(undefined)
    }
  }

  return (
    <>
      {board.archived_count > 0 && (
        <button
          ref={triggerRef}
          type="button"
          className="archive-toggle"
          aria-haspopup="dialog"
          onClick={() => {
            setQuery('')
            setCards(undefined)
            setLoadError(undefined)
            setRestoreError(undefined)
            setOpen(true)
          }}
        >
          {t('archive.toggle')} <span>{board.archived_count}</span>
        </button>
      )}
      {open && (
        <dialog
          className="column-editor archive-dialog"
          ref={dialogRef}
          aria-labelledby={headingId}
          {...backdropDismiss}
          onCancel={(event) => {
            event.preventDefault()
            if (!restoring) close()
          }}
        >
          <div className="editor-content">
            <h2 id={headingId}>{t('archive.title')}</h2>
            <label className="editor-field">
              {t('archive.filter')}
              <input ref={filterRef} type="search" value={query} onChange={(event) => setQuery(event.target.value)} />
            </label>
            {loadError && <p className="editor-error" role="alert">{t('archive.loadError', { error: loadError })}</p>}
            {!cards && !loadError && <p role="status">{t('archive.loading')}</p>}
            {matches?.length === 0 && (
              <p role="status">{cards?.length ? t('archive.noMatches') : t('archive.empty')}</p>
            )}
            {matches && matches.length > 0 && (
              <ul className="archive-list">
                {matches.map((card) => (
                  <li key={card.id}>
                    <div>
                      <div className="archive-task"><span>{card.id}</span> {card.title}</div>
                      <div className="archive-task-details">
                        <StatusMark name={columns.get(card.status)?.name ?? card.status} color={columns.get(card.status)?.color} />
                        {card.priority && <PriorityMark priority={card.priority} />}
                        {card.updated && (
                          <time dateTime={card.updated} title={card.updated}>{t('archive.archivedAt', { date: formatUpdated(card.updated) })}</time>
                        )}
                      </div>
                    </div>
                    {!locked && (
                      <button
                        type="button"
                        aria-label={t('archive.restoreTask', { id: card.id })}
                        aria-disabled={Boolean(restoring)}
                        onClick={() => void restore(card.id)}
                      >
                        {restoring === card.id ? t('archive.restoring') : t('archive.restore')}
                      </button>
                    )}
                  </li>
                ))}
              </ul>
            )}
            {restoreError && <p className="editor-error" role="alert">{t('archive.restoreError', { error: restoreError })}</p>}
            <div className="editor-actions">
              <button type="button" disabled={Boolean(restoring)} onClick={() => close()}>{t('common.close')}</button>
            </div>
          </div>
        </dialog>
      )}
    </>
  )
}
