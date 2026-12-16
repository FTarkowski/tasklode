import type { RefObject } from 'react'
import { useLayoutEffect, useRef, useState } from 'react'
import { KeyboardSensor, PointerSensor } from '@dnd-kit/react'
import type { BeforeDragStartEvent, DragDropManager, DragEndEvent, DragMoveEvent, DragStartEvent } from '@dnd-kit/react'
import { isSortable } from '@dnd-kit/react/sortable'
import { Accessibility, AutoScroller, Feedback, PointerActivationConstraints } from '@dnd-kit/dom'
import type { Card } from './api.ts'
import { dropSlot } from './cardMove.ts'
import type { CardPosition } from './cardMove.ts'
import { t } from './i18n/index.ts'

// Let the keyboard sensor handle pickup, drop and cancellation. The board moves by slots.
class BoardKeyboardSensor extends KeyboardSensor {
  constructor(manager: DragDropManager) {
    super(manager, {
      preventActivation: (event, source) => event.key === 'Enter' || event.target !== (source.handle ?? source.element),
    })
  }

  protected handleMove(_direction: 'up' | 'down' | 'left' | 'right', event: KeyboardEvent) {
    event.preventDefault()
    this.manager.actions.move({ event, to: this.manager.dragOperation.position.current })
  }
}

export const boardSensors = [
  PointerSensor.configure({
    activationConstraints: (event) => event.pointerType === 'touch'
      ? [new PointerActivationConstraints.Delay({ value: 200, tolerance: 8 })]
      : [new PointerActivationConstraints.Distance({ value: 5 })],
  }),
  BoardKeyboardSensor,
]

export const boardPlugins: NonNullable<ConstructorParameters<typeof DragDropManager>[0]>['plugins'] = (defaults) => [
  ...defaults.filter((plugin) => plugin !== Accessibility && plugin !== AutoScroller && plugin !== Feedback),
  AutoScroller.configure({ threshold: { x: 0.12, y: 0.15 } }),
  Feedback.configure({ keyboardTransition: { duration: 160 } }),
]

type Point = { x: number; y: number }
type Preview = { id: string; origin: CardPosition; position: CardPosition | null; keyboard: boolean }
type FocusTarget = { id: string; status: string; fallback?: HTMLElement }

function pointerPosition(board: HTMLElement, point: Point, id: string): CardPosition | null {
  const column = document.elementFromPoint(point.x, point.y)?.closest('.column')
  const list = column?.querySelector<HTMLElement>('[data-drop-column]')
  const status = list?.dataset.dropColumn
  if (!list || status === undefined || !board.contains(list)) return null

  let index = 0
  for (const slot of list.querySelectorAll<HTMLElement>('[data-task-slot]')) {
    if (slot.dataset.taskSlot === id) continue
    const { top, height } = slot.getBoundingClientRect()
    if (point.y < top + height / 2) break
    index++
  }
  return { status, index }
}

export function useBoardDrag({ boardRef, cards, disabled, onDragChange, onDrop }: {
  boardRef: RefObject<HTMLDivElement | null>
  cards: Card[]
  disabled: boolean
  onDragChange: (dragging: boolean) => void
  onDrop: (id: string, origin: CardPosition, position: CardPosition) => boolean
}) {
  const active = useRef<Preview | null>(null)
  const activeManager = useRef<DragDropManager | null>(null)
  const pointer = useRef<Point | null>(null)
  const pointerDragged = useRef(false)
  const focusAfterMove = useRef<FocusTarget | null>(null)
  const [preview, setPreview] = useState<Preview | null>(null)
  const [announcement, setAnnouncement] = useState('')

  function lists() {
    return Array.from(boardRef.current?.querySelectorAll<HTMLUListElement>('[data-drop-column]') ?? [])
  }

  useLayoutEffect(() => {
    if (disabled) activeManager.current?.actions.stop({ canceled: true })
  }, [disabled])

  useLayoutEffect(() => {
    const focus = focusAfterMove.current
    const board = boardRef.current
    if (!focus || !board) return

    const current = document.activeElement
    if (current !== document.body && current !== focus.fallback && current?.getAttribute('data-card-id') !== focus.id) {
      focusAfterMove.current = null
      return
    }

    const card = Array.from(board.querySelectorAll<HTMLElement>('[data-card-id]'))
      .find((element) => element.dataset.cardId === focus.id)
    const status = cards.find(({ id }) => id === focus.id)?.status ?? focus.status
    const column = Array.from(board.querySelectorAll<HTMLElement>('[data-drop-column]'))
      .find((element) => element.dataset.dropColumn === status)
    const next = card ?? column ?? board
    focus.fallback = next
    if (current !== next) next.focus({ preventScroll: true })
  }, [boardRef, cards])

  function describe(position: CardPosition, drop = false) {
    const column = lists().find((list) => list.dataset.dropColumn === position.status)
    const name = column?.dataset.columnName ?? position.status
    return drop && column?.dataset.sorted === 'true'
      ? t('drag.sortedColumn', { column: name })
      : t('drag.position', { position: position.index + 1, column: name })
  }

  function project(position: CardPosition | null) {
    const drag = active.current
    if (!drag || (drag.position?.status === position?.status && drag.position?.index === position?.index)) return

    active.current = { ...drag, position }
    setPreview(active.current)
    setAnnouncement(position ? t('drag.moved', { id: drag.id, position: describe(position, true) }) : t('drag.outside', { id: drag.id }))
  }

  function updatePointer(point: Point) {
    pointer.current = point
    if (active.current && boardRef.current) project(pointerPosition(boardRef.current, point, active.current.id))
  }

  function onBeforeDragStart(event: BeforeDragStartEvent) {
    if (disabled) event.preventDefault()
  }

  function onDragStart({ operation }: DragStartEvent, manager: DragDropManager) {
    const { source, activatorEvent } = operation
    if (!isSortable(source) || typeof source.initialGroup !== 'string') return

    const origin = { status: source.initialGroup, index: source.initialIndex }
    const keyboard = activatorEvent instanceof KeyboardEvent
    activeManager.current = manager
    active.current = { id: String(source.id), origin, position: origin, keyboard }
    onDragChange(true)
    pointer.current = keyboard ? null : operation.position.current
    if (!keyboard) pointerDragged.current = true
    setPreview(active.current)
    setAnnouncement(t('drag.pickedUp', { id: source.id, position: describe(origin) }))
  }

  function onDragMove(event: DragMoveEvent, manager: DragDropManager) {
    const drag = active.current
    if (!drag || disabled) return
    if (!drag.keyboard) {
      if (event.to) updatePointer(event.to)
      return
    }

    const { position, origin } = drag
    if (!position || !(event.nativeEvent instanceof KeyboardEvent)) return
    const columns = lists()
    const columnIndex = columns.findIndex((column) => column.dataset.dropColumn === position.status)
    const { key } = event.nativeEvent
    const column = columns[columnIndex + Number(key === 'ArrowRight') - Number(key === 'ArrowLeft')]
    const status = column?.dataset.dropColumn
    if (status === undefined) return

    const count = column.querySelectorAll('[data-task-slot]').length - Number(status === origin.status)
    const index = Math.max(0, Math.min(count, position.index + Number(key === 'ArrowDown') - Number(key === 'ArrowUp')))
    if (status === position.status && index === position.index) return

    const destination = { status, index }
    const anchor = column.children[dropSlot(destination, origin)]
    if (!anchor) return
    anchor.scrollIntoView({ block: 'nearest', inline: 'nearest', behavior: 'instant' })
    const { left, width, top, height } = anchor.getBoundingClientRect()
    const sourceHeight = event.operation.source?.element?.getBoundingClientRect().height ?? 0
    project(destination)
    event.preventDefault()
    manager.actions.move({
      to: { x: left + width / 2, y: top + (destination.status === origin.status && index === origin.index ? height : sourceHeight) / 2 },
      propagate: false,
    })
  }

  function onDragEnd(event: DragEndEvent) {
    const drag = active.current
    active.current = null
    activeManager.current = null
    pointer.current = null
    setPreview(null)
    if (drag) onDragChange(false)
    const { source } = event.operation
    if (!drag || !isSortable(source)) return

    const { nativeEvent } = event
    const position = nativeEvent instanceof PointerEvent && boardRef.current
      ? pointerPosition(boardRef.current, { x: nativeEvent.clientX, y: nativeEvent.clientY }, drag.id)
      : drag.position
    const originChanged = source.group !== drag.origin.status || source.index !== drag.origin.index
    if (event.canceled || disabled || originChanged || !position) {
      setAnnouncement(t('drag.cancelled', { id: source.id, position: describe(drag.origin) }))
    } else if (onDrop(drag.id, drag.origin, position)) {
      if (drag.keyboard) focusAfterMove.current = { id: drag.id, status: position.status }
      setAnnouncement(t('drag.dropped', { id: source.id, position: describe(position, true) }))
    } else {
      setAnnouncement(t('drag.stayed', { id: source.id, position: describe(drag.origin) }))
    }
  }

  return {
    preview, announcement,
    canOpenCard: (pointerClick: boolean) => !active.current && !(pointerClick && pointerDragged.current),
    resetPointerDrag: () => { pointerDragged.current = false },
    dragHandlers: { onBeforeDragStart, onDragStart, onDragMove, onDragEnd },
    updateAfterScroll: () => { if (pointer.current && !disabled) updatePointer(pointer.current) },
  }
}
