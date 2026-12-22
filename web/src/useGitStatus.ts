import { useEffect, useMemo, useState } from 'react'
import { commitTasks } from './api.ts'
import type { GitStatus, GitTarget } from './api.ts'
import { gitCommitUnavailable, gitPreviewChanged, taskCommitMessage } from './gitStatus.ts'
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
}, target: GitTarget | undefined, locked: boolean, offline: boolean, open = true) {
  const [commitError, setCommitError] = useState('')
  const [draft, setDraft] = useState<string>()
  const [saving, setSaving] = useState(false)
  const [preview, setPreview] = useState(status)
  const [excluded, setExcluded] = useState(new Set<string>())
  const [refreshFrom, setRefreshFrom] = useState<GitStatus>()
  const refreshing = !!refreshFrom && refreshFrom === status

  // Keep the reviewed paths stable while live reload updates the toolbar.
  if (!open || !preview?.dirty.length || !status || (refreshFrom && !refreshing)) {
    if (preview !== status) setPreview(status)
    if (refreshFrom && !refreshing) setRefreshFrom(undefined)
  }
  const changed = preview && status && gitPreviewChanged(preview, status)
  const selected = useMemo(() => preview?.dirty.filter((path) => !excluded.has(path)) ?? [], [preview, excluded])
  const unavailable = gitCommitUnavailable(preview, error, locked, offline)
    || (refreshing ? t('git.loading') : changed ? t('git.previewChanged') : !selected.length ? t('git.selectFiles') : '')
  const suggestion = useMemo(() =>
    taskCommitMessage(selected, preview?.id_prefix ?? null, preview?.task_ids), [preview, selected])
  const message = draft ?? suggestion

  function toggle(path: string) {
    const next = new Set(excluded)
    if (!next.delete(path)) next.add(path)
    setExcluded(next)
  }

  function refreshPreview() {
    setCommitError('')
    setRefreshFrom(status)
    reload()
  }

  async function commit() {
    if (!target || !preview || unavailable || saving || commitError || !message.trim()) return
    setSaving(true)
    try {
      await commitTasks(message, target, preview.dirty, excluded)
      setDraft(undefined)
      refreshPreview()
    } catch (failure) {
      setCommitError(failure instanceof Error ? failure.message : t('git.commitError'))
    } finally {
      setSaving(false)
    }
  }

  return { preview, excluded, toggle, message, unavailable, committing: saving, commitError, setDraft, commit, refreshPreview, changed }
}
