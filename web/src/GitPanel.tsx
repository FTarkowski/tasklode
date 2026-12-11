import { useId, useState } from 'react'
import { commitTasks } from './api.ts'
import type { useGitStatus } from './useGitStatus.ts'
import type { GitStatus } from './api.ts'
import { taskCommitMessage } from './gitStatus.ts'
import { t } from './i18n/index.ts'

function gitSummary(status: GitStatus) {
  return t('git.summary', {
    branch: status.branch,
    state: status.dirty.length ? t('git.state.dirty') : t('git.state.clean'),
    ahead: status.ahead,
    behind: status.behind,
  })
}

export function GitIndicator({ status, error, onClick }: {
  status?: GitStatus
  error: string
  onClick: (trigger: HTMLButtonElement) => void
}) {
  const label = status ? gitSummary(status) : error || t('git.status')
  return (
    <button className="git-trigger" type="button" aria-haspopup="dialog" aria-label={label} title={label}
      onClick={(event) => onClick(event.currentTarget)}>
      {!!status?.dirty.length && <span className="status-dot" aria-hidden="true" />}
      <span className="git-branch">{status?.branch ?? t('git.label')}</span>
      {status && <span className="git-counts" aria-hidden="true">↑{status.ahead} ↓{status.behind}</span>}
    </button>
  )
}

export default function GitPanel({ git, locked, offline }: {
  git: ReturnType<typeof useGitStatus>
  locked: boolean
  offline: boolean
}) {
  const { status, error, reload } = git
  const messageId = useId()
  const [commitError, setCommitError] = useState('')
  const [draft, setDraft] = useState<string>()
  const [committing, setCommitting] = useState(false)
  const dirty = Boolean(status?.dirty.length)
  const message = draft ?? taskCommitMessage(status?.dirty ?? [], status?.id_prefix ?? null, status?.task_ids)

  async function commit() {
    if (locked || offline || committing || !dirty || !message.trim()) return
    setCommitting(true)
    setCommitError('')
    try {
      await commitTasks(message)
      setDraft(undefined)
      reload()
    } catch (failure) {
      setCommitError(failure instanceof Error ? failure.message : t('git.commitError'))
    } finally {
      setCommitting(false)
    }
  }

  return (
    <>
      {!status && <p role="status">{error || (offline ? t('git.offline') : t('git.loading'))}</p>}
      {status && (
        <>
          <p>{gitSummary(status)}</p>
          <section className="settings-group">
            <h3>{t('git.changedFiles')}</h3>
            {dirty ? <ul className="git-files">
              {status.dirty.map((path, index) => <li key={index}>{path}</li>)}
            </ul> : <p>{t('git.noChanges')}</p>}
          </section>
          <section className="settings-group">
            <h3>{t('git.lastCommit')}</h3>
            {status.last_commit ? <>
              <p>{status.last_commit.subject}</p>
              <p className="git-commit-meta"><code title={status.last_commit.hash}>{status.last_commit.hash.slice(0, 7)}</code>
                {' · '}{status.last_commit.author}{' · '}<time dateTime={status.last_commit.date}>{status.last_commit.date.slice(0, 10)}</time>
              </p>
            </> : <p>{t('git.noCommits')}</p>}
          </section>
          {!locked && dirty && (
            <form className="git-commit-form" onSubmit={(event) => {
              event.preventDefault()
              void commit()
            }}>
              <label htmlFor={messageId}>{t('git.message')}</label>
              <input id={messageId} value={message} onChange={(event) => setDraft(event.target.value)} disabled={committing} />
              <button type="submit" disabled={committing || offline || !message.trim()}>{committing ? t('git.committing') : t('git.commit')}</button>
            </form>
          )}
        </>
      )}
      {commitError && <p className="editor-error" role="alert">{commitError}</p>}
    </>
  )
}
