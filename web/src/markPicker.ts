export function nextMarkIndex(labels: readonly string[], index: number, key: string): number {
  if (labels.length === 0) return -1
  switch (key) {
    case 'ArrowDown': return (index + 1) % labels.length
    case 'ArrowUp': return index < 0 ? labels.length - 1 : (index - 1 + labels.length) % labels.length
    case 'Home': return 0
    case 'End': return labels.length - 1
    default: {
      if (key.length !== 1 || key === ' ') return -1
      const start = index + 1
      const prefix = key.toLocaleLowerCase()
      const matches = (label: string) => label.toLocaleLowerCase().startsWith(prefix)
      const after = labels.slice(start).findIndex(matches)
      return after < 0 ? labels.findIndex(matches) : start + after
    }
  }
}
