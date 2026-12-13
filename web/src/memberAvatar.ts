import type { BoardUser } from './api.ts'

export function avatarPresentation(member: BoardUser, show: boolean, failedSrc?: string) {
  if (!show || (!member.github && !member.gitlab)) return null
  const words = (member.name?.trim() || member.id.slice(1)).split(/[\s_-]+/u).filter(Boolean)
  const initials = (words.length > 1
    ? words.slice(0, 2).map((word) => [...word][0])
    : [...(words[0] ?? '?')].slice(0, 2)).join('').toUpperCase()
  // shortcut: GitLab uses initials, add a remote image only if there is a stable public URL.
  const src = member.github && `https://github.com/${encodeURIComponent(member.github)}.png?size=40`
  return { initials, src: src && src !== failedSrc ? src : undefined }
}
