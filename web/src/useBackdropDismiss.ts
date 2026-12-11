import { useRef } from 'react'
import type { MouseEvent, PointerEvent } from 'react'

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
