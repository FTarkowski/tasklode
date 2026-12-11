import { useContext } from 'react'
import type { AnimationEvent, CSSProperties } from 'react'
import { PriorityColors } from './priorityColors.ts'
import { t } from './i18n/index.ts'
import './priority-ripple.css'

function syncRipple(event: AnimationEvent<HTMLSpanElement>) {
  if (event.animationName !== 'priority-ripple') return
  for (const animation of event.currentTarget.getAnimations({ subtree: true })) {
    if (animation instanceof CSSAnimation && animation.animationName === 'priority-ripple') {
      animation.startTime = 0
    }
  }
}

export default function PriorityMark({ priority, live = false, announce = false }: {
  priority: string
  live?: boolean
  announce?: boolean
}) {
  const colors = useContext(PriorityColors)
  const color = Object.hasOwn(colors, priority) ? colors[priority] : undefined
  const custom = color?.startsWith('#') ? color : color ? `var(--color-${color})` : undefined
  return (
    <span className="priority-mark" data-priority={priority} data-live={live || undefined}
      style={custom ? { '--priority-color': custom } as CSSProperties : undefined}
      onAnimationStart={live ? syncRipple : undefined}>
      {(custom || priority === 'high' || priority === 'critical') && <span className="priority-symbol" aria-hidden="true" />}
      {announce && <span className="visually-hidden">{t('card.priority', { priority })}</span>}
      <span className="mark-label" aria-hidden={announce || undefined}>{priority}</span>
    </span>
  )
}
