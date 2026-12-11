import { t } from './i18n/index.ts'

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
