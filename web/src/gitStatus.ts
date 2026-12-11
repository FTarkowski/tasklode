export function taskCommitMessage(paths: string[], idPrefix: string | null): string {
  if (idPrefix === null) return 'Update tasks'
  const prefix = idPrefix + '-'
  // shortcut: infer IDs from conventional file names; read frontmatter if adopted names need suggestions.
  const ids = new Set(paths.flatMap((path) => {
    const name = path.split('/').at(-1) ?? ''
    if (!name.startsWith(prefix)) return []
    const number = /^(\d+)(?:-.+)?\.md$/.exec(name.slice(prefix.length))?.[1]
    return number ? [prefix + number] : []
  }))
  const sorted = [...ids].sort((a, b) => a.localeCompare(b, 'en', { numeric: true }))
  return sorted.length ? `Update tasks: ${sorted.join(', ')}` : 'Update tasks'
}
