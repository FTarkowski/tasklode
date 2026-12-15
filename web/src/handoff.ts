export interface HandoffRange {
  start: number
  content_start: number
  end: number
}

// Match the task file's top-level ATX section rules and keep UTF-16 offsets.
export function handoffRange(body: string): HandoffRange | undefined {
  return sectionRange(body, 'Handoff')
}

export function sectionRange(body: string, name: string): HandoffRange | undefined {
  let offset = 0
  let section: HandoffRange | undefined
  let fence: string | undefined
  let comment = false
  for (const raw of body.split('\n')) {
    const start = offset
    offset = Math.min(body.length, offset + raw.length + 1)
    const line = raw.replace(/\r+$/, '')
    if (comment) {
      comment = !line.includes('-->')
      continue
    }
    if (line.startsWith('    ')) continue
    const text = line.replace(/^ {0,3}/, '')
    if (fence) {
      const closing = /^(`{3,}|~{3,})\s*$/.exec(text)?.[1]
      if (closing?.startsWith(fence)) fence = undefined
      continue
    }
    if (text.startsWith('<!--')) {
      comment = !text.includes('-->')
      continue
    }
    const opening = /^(`{3,})(?!`)[^`]*$|^(~{3,})/.exec(text)
    if (opening) {
      fence = opening[1] ?? opening[2]
      continue
    }
    const heading = /^(#{1,2})(?:[ \t]|$)/.exec(text)
    if (!heading) continue
    if (section) return { ...section, end: start }
    if (heading[1] === '##' && text.slice(2).trim() === name) {
      section = { start, content_start: offset, end: body.length }
    }
  }
  return section
}
