import { useRef } from 'react'
import type { KeyboardEvent, MouseEvent, PointerEvent } from 'react'

function hitsBackdrop({ target, currentTarget, clientX, clientY }: MouseEvent<HTMLDialogElement>) {
  if (target !== currentTarget) return false
  const { left, right, top, bottom } = currentTarget.getBoundingClientRect()
  return clientX < left || clientX >= right || clientY < top || clientY >= bottom
}

export function useBackdropDismiss(onDismiss: () => void) {
  const pointerDownOnBackdrop = useRef(false)

  return {
    onPointerDownCapture(event: PointerEvent<HTMLDialogElement>) {
      pointerDownOnBackdrop.current = event.button === 0 && hitsBackdrop(event)
    },
    onClick(event: MouseEvent<HTMLDialogElement>) {
      const fromBackdrop = pointerDownOnBackdrop.current
      pointerDownOnBackdrop.current = false
      if (fromBackdrop && hitsBackdrop(event)) onDismiss()
    },
  }
}

export function keepFocus(event: KeyboardEvent<HTMLDialogElement>) {
  if (event.defaultPrevented || event.key !== 'Tab') return
  const controls = Array.from(event.currentTarget.querySelectorAll<HTMLElement>(
    'button:enabled, input:enabled, select:enabled, textarea:enabled, a[href], [tabindex="0"]',
  )).filter((control) => control.tabIndex >= 0 && control.getClientRects().length > 0)
  const edge = event.shiftKey ? controls[0] : controls.at(-1)
  if (document.activeElement === edge) {
    event.preventDefault()
    const next = event.shiftKey ? controls.at(-1) : controls[0]
    next?.focus()
  }
}
