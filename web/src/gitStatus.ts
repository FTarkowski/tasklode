import { t } from './i18n/index.ts'

export function taskCommitMessage(paths: string[], idPrefix: string | null): string {
  if (idPrefix === null) return t('git.suggestedMessage')
  const prefix = idPrefix + '-'
  const canonical = /^[A-Z][A-Z0-9]{0,9}$/.test(idPrefix)
  // shortcut: infer IDs from conventional file names; read frontmatter if adopted names need suggestions.
  const ids = new Set(paths.flatMap((path) => {
    const name = path.split('/').at(-1) ?? ''
    if (canonical) return /^([A-Z][A-Z0-9]{0,9}-\d+)(?:-.+)?\.md$/.exec(name)?.slice(1) ?? []
    if (!name.startsWith(prefix)) return []
    const number = /^(\d+)(?:-.+)?\.md$/.exec(name.slice(prefix.length))?.[1]
    return number ? [prefix + number] : []
  }))
  const sorted = [...ids].sort((a, b) => a.localeCompare(b, 'en', { numeric: true }))
  return sorted.length ? t('git.suggestedMessageWithIds', { ids: sorted.join(', ') }) : t('git.suggestedMessage')
}
