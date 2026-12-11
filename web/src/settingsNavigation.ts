import { createContext } from 'react'

export const sections = ['profile', 'appearance', 'members', 'board', 'git', 'about'] as const
export type SettingsSection = typeof sections[number]

export const SettingsNavigation = createContext<((section: SettingsSection, trigger?: HTMLElement | null) => void) | null>(null)

export function settingsFromUrl(params: URLSearchParams): SettingsSection | null {
  const section = params.get('settings')
  return sections.find((candidate) => candidate === section) ?? null
}
