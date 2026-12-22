import { useCallback, useEffect, useId, useRef, useState } from 'react'
import { getGit, getGitRepositories } from './api.ts'
import type { GitRepositoryStatus } from './api.ts'
import { withUrlParam } from './cardPanel.ts'
import { gitStatusPreview, isNonTaskFile } from './gitStatus.ts'
import { t } from './i18n/index.ts'
import { useGitCommit, useGitData } from './useGitStatus.ts'

type GitCommit = ReturnType<typeof useGitCommit>

function ChangedFiles({ state }: { state: GitCommit }) {
  const { preview } = state
  if (!preview?.dirty.length) return null
  return (
    <ul className="git-files" aria-label={t('git.changedFiles')}>
      {preview.dirty.map((path) => <li key={path}>
        {preview.repository_wide ? <label>
          <input type="checkbox" checked={!state.excluded.has(path)} disabled={state.committing}
            onChange={() => state.toggle(path)} />
          <span><bdi>{path}</bdi>{isNonTaskFile(preview, path) && <small>{t('git.notTaskFile')}</small>}</span>
        </label> : path}
      </li>)}
    </ul>
  )
}

function CommitForm({ state }: { state: GitCommit }) {
  const messageId = useId()
  const reasonId = useId()
  return (
    <form className="git-commit-form" onSubmit={(event) => {
      event.preventDefault()
      void state.commit()
    }}>
      {!!state.preview?.dirty.length && <>
        <label htmlFor={messageId}>{t('git.message')}</label>
        <input id={messageId} value={state.message} onChange={(event) => state.setDraft(event.target.value)} disabled={state.committing} />
      </>}
      {state.changed || state.commitError
        ? <button type="button" disabled={state.committing} onClick={state.refreshPreview}>{t('git.refreshPreview')}</button>
        : <button type="submit" disabled={state.committing || !!state.unavailable || !state.message.trim()}
        aria-describedby={state.unavailable ? reasonId : undefined}>
        {t(state.committing ? 'git.committing' : 'git.commit')}
      </button>}
      {state.unavailable && !state.commitError && <p className="git-commit-feedback" id={reasonId} role="status">{state.unavailable}</p>}
      {state.commitError && <p className="git-commit-feedback editor-error" role="alert">{state.commitError}</p>}
    </form>
  )
}

export function GitQuickCommit({ boardId, refresh, offline, locked, onCommit, onSettings }: {
  boardId?: string
  refresh: number
  offline: boolean
  locked: boolean
  onCommit: () => void
  onSettings: (trigger: HTMLButtonElement) => void
}) {
  const trigger = useRef<HTMLButtonElement>(null)
  const control = useRef<HTMLDivElement>(null)
  const panel = useRef<HTMLDivElement>(null)
  const tooltipId = useId()
  const panelId = useId()
  const [open, setOpen] = useState(false)
  const [hideTooltip, setHideTooltip] = useState(false)
  const load = useCallback((signal: AbortSignal) => getGit(boardId, signal), [boardId])
  const { status, error, reload } = useGitData(load, refresh, offline)
  const state = useGitCommit({ status, error, reload: onCommit }, boardId === undefined ? undefined : { board: boardId },
    locked || boardId === undefined, offline, open)
  const preview = status && gitStatusPreview(status)

  function position() {
    if (!trigger.current || !control.current) return
    const { bottom, right } = trigger.current.getBoundingClientRect()
    control.current.style.setProperty('--git-top', `${bottom}px`)
    control.current.style.setProperty('--git-right', `${right}px`)
  }

  useEffect(() => {
    function dismissTooltip(event: KeyboardEvent) {
      if (event.key === 'Escape') setHideTooltip(true)
    }

    window.addEventListener('resize', position)
    window.addEventListener('keydown', dismissTooltip)
    return () => {
      window.removeEventListener('resize', position)
      window.removeEventListener('keydown', dismissTooltip)
    }
  }, [])

  return (
    <div className="git-control" ref={control} onPointerEnter={() => {
      position()
      setHideTooltip(false)
    }}>
      <button className="git-trigger" ref={trigger} type="button" aria-haspopup="dialog"
        aria-label={status?.branch ?? t('git.label')} aria-describedby={tooltipId}
        aria-controls={panelId} aria-expanded={open} popoverTarget={panelId}
        onFocus={() => {
          position()
          setHideTooltip(false)
        }}
        onClick={() => {
          position()
          setHideTooltip(true)
        }}>
        {!!status?.dirty.length && <span className="status-dot" aria-hidden="true" />}
        <span className="git-branch">{status?.branch ?? t('git.label')}</span>
        {status && <span className="git-counts" aria-hidden="true">↑{status.ahead} ↓{status.behind}</span>}
      </button>
      <div id={tooltipId} className="git-tooltip" role="tooltip" data-dismissed={hideTooltip || undefined}>
        <p>{preview?.summary ?? state.unavailable}</p>
        {!!preview?.paths.length && <ul className="git-files">
          {preview.paths.map((path, index) => <li key={index}>{path}</li>)}
        </ul>}
        {!!preview?.remaining && <p>{t('git.moreFiles', { count: preview.remaining })}</p>}
      </div>
      <div id={panelId} ref={panel} className="git-popover" popover="auto"
        role="dialog" aria-label={t('git.status')} tabIndex={-1}
        onToggle={(event) => {
          const expanded = event.newState === 'open'
          setOpen(expanded)
          if (expanded) {
            reload()
            event.currentTarget.focus({ preventScroll: true })
          } else if (!document.querySelector('dialog[open], [popover]:popover-open')) {
            trigger.current?.focus({ preventScroll: true })
            setHideTooltip(true)
          }
        }}>
        {open && <>
          {!!state.preview?.dirty.length && <section className="settings-group">
            <h3>{t('git.changedFiles')}</h3>
            <ChangedFiles state={state} />
          </section>}
          <CommitForm state={state} />
          <a className="git-settings-link" href={withUrlParam(location.href, 'settings', 'git').href} onClick={(event) => {
            if (event.button !== 0 || event.altKey || event.ctrlKey || event.metaKey || event.shiftKey || !trigger.current) return
            event.preventDefault()
            panel.current?.hidePopover()
            onSettings(trigger.current)
          }}>{t('git.moreInSettings')}</a>
        </>}
      </div>
    </div>
  )
}

function RepositoryPanel({ status, locked, offline, onCommit }: {
  status: GitRepositoryStatus
  locked: boolean
  offline: boolean
  onCommit: () => void
}) {
  const state = useGitCommit({ status, error: '', reload: onCommit }, { repository: status.path }, locked, offline)
  return (
    <section className="settings-group">
      <h3>{status.path === '.' ? t('git.rootRepository') : status.path}</h3>
      <p>{gitStatusPreview(status).summary}</p>
      <ChangedFiles state={state} />
      {status.last_commit ? <>
        <p>{t('git.lastCommit')}</p>
        <p>{status.last_commit.subject}</p>
        <p className="git-commit-meta"><code title={status.last_commit.hash}>{status.last_commit.hash.slice(0, 7)}</code>
          {' · '}{status.last_commit.author}{' · '}<time dateTime={status.last_commit.date}>{status.last_commit.date.slice(0, 10)}</time>
        </p>
      </> : <p>{t('git.noCommits')}</p>}
      <CommitForm state={state} />
    </section>
  )
}

export default function GitPanel({ refresh, offline, locked, onCommit }: {
  refresh: number
  offline: boolean
  locked: boolean
  onCommit: () => void
}) {
  const { status, error } = useGitData(getGitRepositories, refresh, offline)
  if (!status) return <p role="status">{offline ? t('git.offline') : error || t('git.loading')}</p>
  return status.map((repository) => <RepositoryPanel key={repository.path}
    status={repository} locked={locked} offline={offline} onCommit={onCommit} />)
}
