import { createContext } from 'react'
import type { Board } from './api.ts'

type PrioritySettings = Pick<Board, 'priority_colors' | 'priority_animations' | 'priority_defaults'>

export const PriorityColors = createContext<PrioritySettings | undefined>(undefined)

export function priorityAppearance(priority: string, settings?: PrioritySettings) {
  const defaults = settings && Object.hasOwn(settings.priority_defaults, priority)
    ? settings.priority_defaults[priority]
    : undefined
  const color = settings && Object.hasOwn(settings.priority_colors, priority)
    ? settings.priority_colors[priority]
    : defaults?.color ?? 'gray'
  const animate = settings && Object.hasOwn(settings.priority_animations, priority)
    ? settings.priority_animations[priority]
    : defaults?.animate ?? false
  return { color, animate }
}
