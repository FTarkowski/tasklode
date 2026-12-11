import { useEffect, useId, useRef, useState } from 'react'
import type { KeyboardEvent, ReactNode } from 'react'

interface MenuAction {
  id?: string
  label: string
  content?: ReactNode
  shortcut?: string
  run: (trigger: HTMLButtonElement) => void
  disabled?: boolean
  danger?: boolean
}

interface MenuGroup {
  label?: string
  actions: MenuAction[]
}

export default function ActionMenu({
  label, className, children, groups,
}: {
  label: string
  className: string
  children: ReactNode
  groups: MenuGroup[]
}) {
  const menuId = useId()
  const triggerRef = useRef<HTMLButtonElement>(null)
  const menuRef = useRef<HTMLDivElement>(null)
  const [open, setOpen] = useState(false)

  function positionMenu() {
    const menu = menuRef.current
    const trigger = triggerRef.current
    if (!menu || !trigger) return

    const { bottom, right } = trigger.getBoundingClientRect()
    menu.style.setProperty('--menu-top', `${Math.ceil(bottom) + 4}px`)
    menu.style.setProperty('--menu-right', `${Math.round(right)}px`)
  }

  useEffect(() => {
    if (!open) return

    window.addEventListener('resize', positionMenu)
    window.addEventListener('scroll', positionMenu, true)
    return () => {
      window.removeEventListener('resize', positionMenu)
      window.removeEventListener('scroll', positionMenu, true)
    }
  }, [open])

  function menuItems() {
    return Array.from(menuRef.current?.querySelectorAll<HTMLButtonElement>('[role="menuitem"]') ?? [])
  }

  function openMenu(last = false) {
    positionMenu()
    menuRef.current?.showPopover()
    menuItems().at(last ? -1 : 0)?.focus()
  }

  function closeMenu() {
    menuRef.current?.hidePopover()
    triggerRef.current?.focus({ preventScroll: true })
  }

  function navigate(event: KeyboardEvent<HTMLDivElement>) {
    if (event.key === 'Escape' || event.key === 'Tab') {
      if (event.key === 'Escape') {
        event.preventDefault()
        event.stopPropagation()
      }
      closeMenu()
      return
    }

    const items = menuItems()
    const index = items.indexOf(document.activeElement as HTMLButtonElement)
    let next: number
    switch (event.key) {
      case 'ArrowDown': next = (index + 1) % items.length; break
      case 'ArrowUp': next = (index - 1 + items.length) % items.length; break
      case 'Home': next = 0; break
      case 'End': next = items.length - 1; break
      default: return
    }
    event.preventDefault()
    items[next]?.focus()
  }

  return (
    <div className="menu-control">
      <button
        ref={triggerRef}
        className={className}
        type="button"
        aria-label={label}
        title={label}
        aria-haspopup="menu"
        aria-expanded={open}
        aria-controls={menuId}
        popoverTarget={menuId}
        onClick={(event) => {
          event.preventDefault()
          if (menuRef.current?.matches(':popover-open')) closeMenu()
          else openMenu()
        }}
        onKeyDown={(event) => {
          if (event.key !== 'ArrowDown' && event.key !== 'ArrowUp') return
          event.preventDefault()
          openMenu(event.key === 'ArrowUp')
        }}
      >
        {children}
      </button>
      <div
        ref={menuRef}
        id={menuId}
        className="action-menu"
        popover="auto"
        role="menu"
        aria-label={label}
        onToggle={(event) => {
          const expanded = event.newState === 'open'
          setOpen(expanded)
          if (!expanded && (document.activeElement === document.body || event.currentTarget.contains(document.activeElement))) {
            triggerRef.current?.focus({ preventScroll: true })
          }
        }}
        onKeyDown={navigate}
      >
        {groups.map(({ label: groupLabel, actions }) => (
          <div className="menu-group" key={groupLabel ?? label} role="group" aria-label={groupLabel}>
            {groupLabel && <div className="menu-label" aria-hidden="true">{groupLabel}</div>}
            {actions.map(({ id, label: actionLabel, content, shortcut, run, disabled, danger }) => (
              <button
                key={id ?? actionLabel}
                className={danger ? 'danger-action' : undefined}
                type="button"
                role="menuitem"
                tabIndex={-1}
                aria-disabled={disabled || undefined}
                onClick={() => {
                  if (disabled || !triggerRef.current) return
                  closeMenu()
                  run(triggerRef.current)
                }}
              >
                {shortcut && <kbd aria-hidden="true">{shortcut}</kbd>}
                {content ?? actionLabel}
              </button>
            ))}
          </div>
        ))}
      </div>
    </div>
  )
}
