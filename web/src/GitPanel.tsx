import { useEffect, useId, useState } from 'react'
import { commitTasks, getGit } from './api.ts'
import type { GitStatus } from './api.ts'
import { taskCommitMessage } from './gitStatus.ts'
import { t } from './i18n/index.ts'

export default function GitPanel({ refresh, locked, offline }: {
  refresh: number
  locked: boolean
  offline: boolean
}) {
  const panelId = useId()
  const headingId = useId()
  const [status, setStatus] = useState<GitStatus>()
  const [readError, setReadError] = useState('')
  const [commitError, setCommitError] = useState('')
  const [draft, setDraft] = useState<string>()
  const [committing, setCommitting] = useState(false)
  const [opened, setOpened] = useState(0)
  const dirty = Boolean(status?.dirty.length)
  const message = draft ?? taskCommitMessage(status?.dirty ?? [], status?.id_prefix ?? null)

  useEffect(() => {
    if (committing || offline) return
    const controller = new AbortController()
    getGit(controller.signal).then((next) => {
      if (controller.signal.aborted) return
      setStatus(next)
      setReadError('')
    }, (error: unknown) => {
      if (controller.signal.aborted) return
      setStatus(undefined)
      setReadError(error instanceof Error ? error.message : t('git.readError'))
    })
    return () => controller.abort()
  }, [refresh, opened, committing, offline])

  async function commit() {
    if (locked || offline || committing || !dirty || !message.trim()) return
    setCommitting(true)
    setCommitError('')
    try {
      await commitTasks(message)
      setDraft(undefined)
      setStatus(undefined)
    } catch (error) {
      setCommitError(error instanceof Error ? error.message : t('git.commitError'))
    } finally {
      setCommitting(false)
    }
  }

  return (
    <>
      <button className="git-trigger" type="button" popoverTarget={panelId}
        aria-label={status ? t('git.summary', {
          branch: status.branch,
          state: dirty ? t('git.state.dirty') : t('git.state.clean'),
          ahead: status.ahead,
          behind: status.behind,
        }) : t('git.status')}
        onClick={() => setOpened((value) => value + 1)}>
        {dirty && <span className="status-dot" aria-hidden="true" />}
        <span className="git-branch">{status?.branch ?? t('git.label')}</span>
        {status && <span className="git-counts" aria-hidden="true">↑{status.ahead} ↓{status.behind}</span>}
      </button>
      <section id={panelId} className="git-panel" popover="auto" aria-labelledby={headingId}>
        <h2 id={headingId}>{t('git.status')}</h2>
        {!status && <p role="status">{readError || (offline ? t('git.offline') : t('git.loading'))}</p>}
        {status && (
          <>
            <h3>{t('git.changedFiles')}</h3>
            {dirty ? <ul className="git-files">
              {status.dirty.map((path, index) => <li key={index}>{path}</li>)}
            </ul> : <p>{t('git.noChanges')}</p>}
            <h3>{t('git.lastCommit')}</h3>
            {status.last_commit ? <>
              <p>{status.last_commit.subject}</p>
              <p className="git-commit-meta"><code title={status.last_commit.hash}>{status.last_commit.hash.slice(0, 7)}</code>
                {' · '}{status.last_commit.author}{' · '}<time dateTime={status.last_commit.date}>{status.last_commit.date.slice(0, 10)}</time>
              </p>
            </> : <p>{t('git.noCommits')}</p>}
            {!locked && dirty && (
              <form className="git-commit-form" onSubmit={(event) => {
                event.preventDefault()
                void commit()
              }}>
                <label htmlFor={`${panelId}-message`}>{t('git.message')}</label>
                <input id={`${panelId}-message`} value={message} onChange={(event) => setDraft(event.target.value)} disabled={committing} />
                <button type="submit" disabled={committing || offline || !message.trim()}>{committing ? t('git.committing') : t('git.commit')}</button>
              </form>
            )}
          </>
        )}
        {commitError && <p className="editor-error" role="alert">{commitError}</p>}
      </section>
    </>
  )
}
