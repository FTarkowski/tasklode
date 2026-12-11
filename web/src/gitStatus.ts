export function taskCommitMessage(paths: string[]): string {
  // shortcut: infer IDs from conventional file names; configure the prefix here if adopted names are ambiguous.
  const ids = new Set(paths.flatMap((path) => {
    const name = path.split('/').at(-1) ?? ''
    const id = /^(.+?-\d+)(?:-.+)?\.md$/.exec(name)?.[1]
    return id ? [id] : []
  }))
  const sorted = [...ids].sort((a, b) => a.localeCompare(b, 'en', { numeric: true }))
  return sorted.length ? `Update tasks: ${sorted.join(', ')}` : 'Update tasks'
}
