import { t } from './i18n/index.ts'
import type { GitStatus } from './api.ts'

export function gitStatusPreview(status: Pick<GitStatus, 'branch' | 'ahead' | 'behind' | 'dirty'>) {
  const count = status.dirty.length
  const paths = status.dirty.slice(0, 3)
  return {
    summary: t('git.summary', {
      branch: status.branch,
      changes: t(count === 1 ? 'git.changedCount.one' : 'git.changedCount.other', { count }),
      ahead: status.ahead,
      behind: status.behind,
    }),
    paths,
    remaining: count - paths.length,
  }
}

export function gitPreviewChanged(preview: GitStatus, current: GitStatus) {
  return preview.repository_wide !== current.repository_wide
    || preview.dirty.length !== current.dirty.length
    || preview.dirty.some((path, index) => path !== current.dirty[index])
}

export function isNonTaskFile(status: GitStatus, path: string) {
  return status.repository_wide && !path.startsWith('.tasklode/') && !Object.hasOwn(status.task_ids, path)
}

export function gitCommitUnavailable(status: GitStatus | undefined, error: string, locked: boolean, offline: boolean) {
  if (offline) return t('git.offline')
  if (!status) return error || t('git.loading')
  if (!status.dirty.length) return t('git.noChanges')
  if (locked) return t('git.locked')
  return ''
}

export function taskCommitMessage(paths: string[], idPrefix: string | null, taskIds: Record<string, string> = {}): string {
  if (idPrefix === null) return t('git.suggestedMessage')
  const prefix = idPrefix + '-'
  const canonical = /^[A-Z][A-Z0-9]{0,9}$/.test(idPrefix)
  // shortcut: fall back to conventional names when frontmatter is unavailable, read Git's previous version if deleted adopted files need suggestions.
  const ids = new Set(paths.flatMap((path) => {
    if (Object.hasOwn(taskIds, path)) return [taskIds[path]]
    const name = path.split('/').at(-1) ?? ''
    if (canonical) return /^([A-Z][A-Z0-9]{0,9}-\d+)(?:-.+)?\.md$/.exec(name)?.slice(1) ?? []
    if (!name.startsWith(prefix)) return []
    const number = /^(\d+)(?:-.+)?\.md$/.exec(name.slice(prefix.length))?.[1]
    return number ? [prefix + number] : []
  }))
  const sorted = [...ids].sort((a, b) => a.localeCompare(b, 'en', { numeric: true }))
  return sorted.length ? t('git.suggestedMessageWithIds', { ids: sorted.join(', ') }) : t('git.suggestedMessage')
}
