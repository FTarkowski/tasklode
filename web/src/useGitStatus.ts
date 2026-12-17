import { useEffect, useMemo, useState } from 'react'
import { commitTasks } from './api.ts'
import type { GitStatus, GitTarget } from './api.ts'
import { gitCommitUnavailable, taskCommitMessage } from './gitStatus.ts'
import { t } from './i18n/index.ts'

export function useGitData<T>(load: (signal: AbortSignal) => Promise<T>, refresh: number, offline: boolean) {
  const [status, setStatus] = useState<T>()
  const [error, setError] = useState('')
  const [revision, setRevision] = useState(0)

  useEffect(() => {
    if (offline) return
    const controller = new AbortController()
    load(controller.signal).then((next) => {
      if (controller.signal.aborted) return
      setStatus(next)
      setError('')
    }, (failure: unknown) => {
      if (controller.signal.aborted) return
      setStatus(undefined)
      const message = failure instanceof Error ? failure.message : ''
      setError(message === 'The Tasklode root is not the root of a Git working tree.'
        ? t('git.notRepository') : message || t('git.readError'))
    })
    return () => controller.abort()
  }, [load, refresh, revision, offline])

  return { status, error, reload: () => setRevision((value) => value + 1) }
}

export function useGitCommit({ status, error, reload }: {
  status?: GitStatus
  error: string
  reload: () => void
}, target: GitTarget | undefined, locked: boolean, offline: boolean) {
  const [commitError, setCommitError] = useState('')
  const [draft, setDraft] = useState<string>()
  const [saving, setSaving] = useState(false)
  const [committedStatus, setCommittedStatus] = useState<GitStatus>()
  const committing = saving || (status !== undefined && committedStatus === status)
  const unavailable = gitCommitUnavailable(status, error, locked, offline)
  const suggestion = useMemo(() =>
    taskCommitMessage(status?.dirty ?? [], status?.id_prefix ?? null, status?.task_ids), [status])
  const message = draft ?? suggestion

  async function commit() {
    if (!target || unavailable || committing || !message.trim()) return
    setSaving(true)
    setCommitError('')
    try {
      await commitTasks(message, target)
      setCommittedStatus(status)
      setDraft(undefined)
      reload()
    } catch (failure) {
      setCommitError(failure instanceof Error ? failure.message : t('git.commitError'))
    } finally {
      setSaving(false)
    }
  }

  return { message, unavailable, committing, commitError, setDraft, commit }
}
