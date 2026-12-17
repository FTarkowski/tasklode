import type { RepositoryOption } from './api.ts'

export const repositoryKey = 'tasklode-repository'

export function selectRepository(repos: RepositoryOption[], explicit: string | null, remembered: string | null) {
  if (explicit !== null) return repos.find(({ slug }) => slug === explicit)
  return repos.find(({ slug, warning }) => slug === remembered && !warning)
    ?? repos.find(({ warning }) => !warning)
}

export function updateRepositoryLabel(repositories: RepositoryOption[], active?: string, name?: string | null) {
  return repositories.map((repo) => repo.slug === active && name != null ? { ...repo, name } : repo)
}
