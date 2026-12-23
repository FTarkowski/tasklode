import type { RefObject } from 'react'
import { Fragment, useEffect, useId, useLayoutEffect, useMemo, useRef, useState } from 'react'
import { DragDropProvider, DragOverlay, useDroppable } from '@dnd-kit/react'
import { useSortable } from '@dnd-kit/react/sortable'
import { archiveColumn, archiveTask, copyTask, deleteStatus, moveStatus, openTaskFile } from './api.ts'
import type { ActivityDisplay, Board, BoardColumn as Column, BoardUser, Card, CardMove, CardOpen, MoveDirection } from './api.ts'
import { AssigneeNames } from './MemberAvatar.tsx'
import ActionMenu from './ActionMenu.tsx'
import BoardSortSelect from './BoardSortSelect.tsx'
import { parseBoardSort, sortBoardCards } from './boardSort.ts'
import type { BoardSort } from './boardSort.ts'
import { displayTaskId, formatDate, formatUpdated, localDate } from './cardDisplay.ts'
import type { DateFormat } from './cardDisplay.ts'
import { dropSlot, resolveCardMove } from './cardMove.ts'
import { cardUrl, opensCard } from './cardPanel.ts'
import ColumnEditor from './ColumnEditor.tsx'
import { clampBoardColumnWidth, defaultBoardColumnWidth, maxColumnWidth, minBoardColumnWidth } from './columnWidths.ts'
import DueDate from './DueDate.tsx'
import EditorDialog from './EditorDialog.tsx'
import { createCardFilter } from './filter.ts'
import { LockIcon, MoreIcon, PlusIcon } from './icons.tsx'
import LinkArrows from './LinkArrows.tsx'
import { linkColor, selectLinkArrows } from './linkArrows.ts'
import { activityDuration } from './liveReload.ts'
import type { CardActivity } from './liveReload.ts'
import PriorityMark from './PriorityMark.tsx'
import StatusMark from './StatusMark.tsx'
import TaskEditor from './TaskEditor.tsx'
import { boardPlugins, boardSensors, useBoardDrag } from './useBoardDrag.ts'
import { t } from './i18n/index.ts'
import { splitCardFields } from './viewFields.ts'
import type { CardField, TaskIdDisplay } from './viewFields.ts'

function ActivityLabel({ activity }: { activity: CardActivity }) {
  const [age] = useState(() => performance.now() - activity.at)
  const [expired, setExpired] = useState(age >= activityDuration)
  useEffect(() => {
    if (expired) return
    const timer = window.setTimeout(() => setExpired(true), activityDuration - (performance.now() - activity.at))
    return () => window.clearTimeout(timer)
  }, [activity.at, expired])
  if (expired) return null

  const label = activity.author
    ? t('card.activity.author', { author: activity.author })
    : t('card.activity.disk')
  return (
    <span className="card-activity" style={{ animationDelay: `${-age}ms` }} title={label}>
      <span>{label}</span>
    </span>
  )
}

type CardPresentation = ReturnType<typeof splitCardFields> & {
  idDisplay?: TaskIdDisplay
  dateFormat?: DateFormat
  membersForAvatars?: ReadonlyMap<string, BoardUser>
}

function CardContent({ card, column, today, presentation, activity }: {
  card: Card; column?: Column; today: string; presentation: CardPresentation; activity?: CardActivity
}) {
  const { heading, details, idDisplay, dateFormat } = presentation
  const createdLabel = card.created && t('date.created', { date: card.created })
  const status = column?.name ?? card.status
  const priority = card.priority && <PriorityMark priority={card.priority} live announce />
  const trailingPriority = heading.at(-1) === 'priority'
  const identityFields = trailingPriority ? heading.slice(0, -1) : heading

  function content(field: CardField) {
    switch (field) {
      case 'status': return { text: status, mark: <StatusMark name={status} color={column?.color} /> }
      case 'area': return { text: card.area, mark: <span className="card-area" title={card.area ?? undefined}>{card.area}</span> }
      case 'id': return { text: card.id, mark: <span className="card-number" title={card.id}>{displayTaskId(card.id, idDisplay)}</span> }
      case 'priority': return { text: card.priority, mark: priority }
      case 'assignees': return {
        text: card.assignees.join(', '),
        mark: presentation.membersForAvatars && <AssigneeNames ids={card.assignees} members={presentation.membersForAvatars} />,
      }
      case 'tags': return { text: card.tags.join(', ') }
      case 'due': return { text: card.due, mark: card.due && <DueDate due={card.due} today={today} format={dateFormat} /> }
      case 'updated': return { text: card.updated, mark: card.updated && (
        <time dateTime={card.updated} title={card.updated}>{formatUpdated(card.updated)}</time>
      ) }
      case 'updated_by': return { text: card.updated_by }
    }
  }

  const metadata = details.map((field) => ({ field, ...content(field) })).filter(({ text }) => text)

  return (
    <>
      <div className="card-heading">
        <span className="card-id">
          {identityFields.map((field) => {
            const { text, mark } = content(field)
            return text && <Fragment key={field}>{mark ?? <span className="card-area" title={text}>{text}</span>}</Fragment>
          })}
        </span>
        {trailingPriority && priority}
      </div>
      <div className="card-title-row">
        <h3 title={card.title}>{card.title}</h3>
        {!!card.blocked_by?.length && <span className="card-link-mark" data-ready={card.ready}
          title={t(card.ready ? 'links.ready' : 'links.blocked')}>
          <span className="visually-hidden">{t(card.ready ? 'links.ready' : 'links.blocked')}</span>
          {card.ready ? <svg viewBox="0 0 16 16" aria-hidden="true"><path d="m3.5 8 3 3 6-6" /></svg> : <LockIcon locked />}
        </span>}
      </div>
      <div className="card-footer">
        {card.has_handoff && column?.review && <span className="card-handoff-badge">{t('card.handoff')}</span>}
        {metadata.length > 0 && (
          <p className="card-details" title={metadata.map(({ text }) => text).join(' · ')}>
            {metadata.map(({ field, text, mark }, index) => (
              <Fragment key={field}>
                {index > 0 && ' · '}
                {mark ?? text}
              </Fragment>
            ))}
          </p>
        )}
        {activity && <ActivityLabel key={card.version} activity={activity} />}
      </div>
      {card.start && <time className="card-created" dateTime={card.start} title={card.start}>
        {t('date.starts', { date: formatDate(card.start.slice(0, 10), dateFormat) })}
      </time>}
      {card.created && <time className="card-created" dateTime={card.created} title={createdLabel} aria-label={createdLabel}>
        {formatDate(card.created, dateFormat)}
      </time>}
    </>
  )
}

type CardActivation = (id: string, element: HTMLElement, clickCount: number) => void

function TaskCard({ boardId, locked, manual, columns, columnCards, onMove, onArchived, onCopy, card, today, presentation, activity, index, highlighted, selected, disabled, placeholder, shift, drop, instructionsId, onActivate, dimmed, onShowLinks }: {
  boardId: string
  locked: boolean
  manual: boolean
  columns: Column[]
  columnCards: Card[]
  onArchived: () => void
  onCopy: (id: string) => void
  onMove: (move: CardMove) => Promise<void>
  card: Card
  today: string
  presentation: CardPresentation
  activity?: CardActivity
  index: number
  highlighted: boolean
  dimmed: boolean
  onShowLinks?: (id: string) => void
  selected: boolean
  disabled: boolean
  placeholder: boolean
  shift: boolean
  drop: boolean
  instructionsId: string
  onActivate: CardActivation
}) {
  const archiving = useRef(false)
  const [feedback, setFeedback] = useState<{ text: string; error?: boolean }>()
  async function fileAction(action: () => Promise<void>, success?: string) {
    setFeedback(undefined)
    try {
      await action()
      if (success) setFeedback({ text: success })
    } catch (error) {
      setFeedback({ text: error instanceof Error ? error.message : t('card.actionError'), error: true })
    }
  }

  async function archive() {
    if (archiving.current || !window.confirm(t('card.archiveConfirm', { id: card.id }))) return
    archiving.current = true
    try {
      await fileAction(async () => {
        await archiveTask(boardId, card.id)
        onArchived()
      })
    } finally {
      archiving.current = false
    }
  }

  const first = columnCards[0]?.id
  const last = columnCards.at(-1)?.id
  const moveActions = locked ? [] : [
    { label: t('menu.position'), actions: manual ? [
      { label: t('card.menu.moveTop'), disabled: disabled || first === card.id, run: () => void onMove({ id: card.id, status: card.status, before: first ?? null }) },
      { label: t('card.menu.moveBottom'), disabled: disabled || last === card.id, run: () => void onMove({ id: card.id, status: card.status, before: null }) },
    ] : [] },
    { label: t('card.menu.moveColumn'), actions: columns.filter(({ id }) => id !== card.status).map(({ id, name, color }) => ({
      id, label: name, content: <StatusMark name={name} color={color} />, disabled, run: () => void onMove({ id: card.id, status: id, before: null }),
    })) },
  ].filter(({ actions }) => actions.length > 0)

  // Keep the source slot in place and let the board render the projected gap.
  const { ref } = useSortable({
    id: card.id, index, group: card.status, type: 'card', accept: 'card', disabled, plugins: [], transition: null,
  })

  return (
    <li className="card-slot" data-task-slot={card.id} data-drop-line={drop} data-shift={shift} data-link-dimmed={dimmed || undefined}>
      <div
        ref={ref}
        className={highlighted ? 'card highlighted-card' : 'card'}
        style={{ animationDelay: `${Math.min(index, 6) * 8}ms` }}
        tabIndex={0}
        role="button"
        aria-haspopup="dialog"
        onClick={(event) => {
          if (!event.defaultPrevented) onActivate(card.id, event.currentTarget, event.detail)
        }}
        onKeyDown={(event) => {
          if (event.defaultPrevented || event.repeat || (event.key !== 'Enter' && !(disabled && event.key === ' '))) return
          event.preventDefault()
          onActivate(card.id, event.currentTarget, 0)
        }}
        aria-describedby={disabled ? undefined : instructionsId}
        data-card-id={card.id}
        data-sortable={!disabled}
        data-placeholder={placeholder}
        data-selected={selected}
      >
        <CardContent card={card} column={columns.find(({ id }) => id === card.status)} today={today} presentation={presentation}
          activity={activity} />
      </div>
      {!placeholder && (
        <div className="card-actions">
          <ActionMenu label={t('card.menu.forCard', { id: card.id })} className="icon-button" groups={[
            { actions: [
              ...(onShowLinks && (card.blocked_by?.length || card.next_steps?.length) ? [
                { label: t('links.show'), run: () => onShowLinks(card.id) },
              ] : []),
              { label: t('card.menu.edit'), shortcut: t('shortcut.enter'), run: (trigger) => onActivate(card.id, trigger, 0) },
              ...(!locked ? [{ label: t('card.menu.openFile'), run: () => void fileAction(() => openTaskFile(boardId, card.id)) }] : []),
              { label: t('card.menu.copyFile'), run: () => onCopy(card.id) },
              { label: t('card.menu.copyPath'), run: () => void fileAction(() => navigator.clipboard.writeText(card.path), t('card.feedback.pathCopied')) },
              { label: t('card.menu.copyLink'), run: () => void fileAction(
                () => navigator.clipboard.writeText(cardUrl(location.href, boardId, card.id).href), t('card.feedback.linkCopied'),
              ) },
            ] },
            ...moveActions,
            ...(!locked ? [{ actions: [{ label: t('card.menu.archive'), danger: true, disabled, run: () => void archive() }] }] : []),
          ]}>
            <MoreIcon />
          </ActionMenu>
        </div>
      )}
      {feedback && (
        <p className={feedback.error ? 'card-action-feedback error' : 'visually-hidden'} role={feedback.error ? 'alert' : 'status'}>
          {feedback.text}
        </p>
      )}
    </li>
  )
}

function BoardColumn({
  board, column, index, cards, visibleCards, today, presentation, highlightedId, activity, currentUser, selectedId, locked, dragDisabled, previewId, dropIndex, sortedDropTarget,
  width = defaultBoardColumnWidth, onResize, onResizeStart, instructionsId, sortOverride, boardSort, onSortChange, onSaved, onHide, onMove, onCopy, onPaste, onActivateCard, removalFocus, activeLinks, onShowLinks,
}: {
  board: Board
  column: Column
  index: number
  cards: Card[]
  visibleCards: Card[]
  today: string
  presentation: CardPresentation
  activeLinks?: ReadonlySet<string>
  onShowLinks?: (id: string) => void
  highlightedId?: string
  activity?: ReadonlyMap<string, CardActivity>
  currentUser?: string | null
  selectedId: string | null
  locked: boolean
  dragDisabled: boolean
  previewId?: string
  dropIndex?: number
  sortedDropTarget: boolean
  width?: number
  onResize?: (width: number) => void
  onResizeStart?: () => void
  sortOverride: BoardSort | null
  boardSort: BoardSort
  onSortChange?: (sort: BoardSort | null) => void
  instructionsId: string
  onSaved: (createdId?: string) => void
  onActivateCard: CardActivation
  onHide: () => void
  onCopy: (id: string) => void
  onPaste?: () => void
  onMove: (move: CardMove) => Promise<void>
  removalFocus: () => HTMLElement | null
}) {
  const [openDialog, setDialog] = useState<{ kind: 'edit' | 'task' | 'archive' | 'delete'; trigger: HTMLButtonElement }>()
  const [sortDialog, setSortDialog] = useState<{ trigger: HTMLButtonElement; value: BoardSort | null }>()
  const sort = sortOverride ?? boardSort
  const [previewWidth, setPreviewWidth] = useState<number>()
  const resizeDrag = useRef<{ pointer: number; x: number; width: number; onStart?: () => void } | null>(null)
  const shownWidth = previewWidth ?? width
  function resize(next: number) {
    const clamped = clampBoardColumnWidth(next)
    if (clamped !== width) onResize?.(clamped)
  }
  const [moving, setMoving] = useState(false)
  const [moveError, setMoveError] = useState<string>()
  const moveTrigger = useRef<HTMLButtonElement>(null)
  const count = visibleCards.length
  const { limit, name } = column
  const { ref } = useDroppable({ id: `column:${column.id}`, accept: 'card', disabled: dragDisabled })
  const overLimit = limit !== null && count > limit
  const dialog = locked ? undefined : openDialog
  const sortAction = {
    label: t('board.sort.label'),
    disabled: !onSortChange,
    run: (trigger: HTMLButtonElement) => setSortDialog({ trigger, value: sortOverride }),
  }
  const hideAction = { label: t('column.menu.hide'), run: onHide }
  if (locked && openDialog) setDialog(undefined)

  useLayoutEffect(() => {
    if (document.activeElement === document.body) moveTrigger.current?.focus({ preventScroll: true })
    moveTrigger.current = null
  }, [index])

  async function move(direction: MoveDirection, trigger: HTMLButtonElement) {
    if (moving) return
    setMoving(true)
    setMoveError(undefined)
    try {
      await moveStatus(board.id, column.id, direction)
      moveTrigger.current = trigger
      onSaved()
    } catch (failure) {
      setMoveError(failure instanceof Error ? failure.message : t('column.moveError'))
    } finally {
      setMoving(false)
    }
  }

  return (
    <section className="column" style={{ flexBasis: shownWidth }} data-column-id={column.id} tabIndex={-1} aria-label={name}>
      <header className="column-heading">
        <div className="column-title">
          <h2><StatusMark name={name} color={column.color} /></h2>
          {sort !== boardSort && (
            <span className="column-sort-indicator" title={t('board.sort.columnOverride')}>
              <span aria-hidden="true">↕</span>
              <span className="visually-hidden">{t('board.sort.columnOverride')}</span>
            </span>
          )}
          <span className={overLimit ? 'count over-limit' : 'count'}>
            <span aria-hidden="true">{count}{limit !== null && `/${limit}`}</span>
            <span className="visually-hidden">
              {limit === null
                ? t(count === 1 ? 'column.count.one' : 'column.count.other', { count })
                : t(limit === 1 ? 'column.limitedCount.one' : 'column.limitedCount.other', { count, limit })}
              {overLimit && t('column.overLimit')}
            </span>
          </span>
          <div className="column-actions">
            <ActionMenu
              label={t('column.menu.forColumn', { name })}
              className="icon-button"
              groups={locked ? [{ label: t('column.menu.group'), actions: [sortAction, hideAction] }] : [
                { label: t('column.menu.group'), actions: [
                  { label: t('column.menu.edit'), run: (trigger) => setDialog({ kind: 'edit', trigger }) },
                  sortAction,
                  hideAction,
                  { label: t('common.delete'), danger: true, run: (trigger) => setDialog({ kind: 'delete', trigger }) },
                ] },
                { label: t('column.menu.items'), actions: [
                  ...(onPaste ? [{ label: t('column.menu.paste'), run: onPaste }] : []),
                  { label: t('column.menu.archiveAll'), disabled: cards.length === 0, run: (trigger) => setDialog({ kind: 'archive', trigger }) },
                ] },
                { label: t('menu.position'), actions: [
                  { label: t('column.menu.moveLeft'), disabled: moving || index === 0, run: (trigger) => void move('left', trigger) },
                  { label: t('column.menu.moveRight'), disabled: moving || index === board.columns.length - 1, run: (trigger) => void move('right', trigger) },
                ] },
              ]}
            >
              <MoreIcon />
            </ActionMenu>
            {!locked && (
              <button
                className="icon-button"
                type="button"
                aria-haspopup="dialog"
                aria-label={t('column.addTaskTo', { name })}
                title={t('column.addTaskTo', { name })}
                onClick={(event) => setDialog({ kind: 'task', trigger: event.currentTarget })}
              >
                <PlusIcon />
              </button>
            )}
          </div>
        </div>
        <p className="column-description" title={column.description || undefined} aria-hidden={!column.description}>
          {column.description}
        </p>
        {moveError && <p className="editor-error" role="alert">{moveError}</p>}
      </header>
      <ul ref={ref} className="cards" role="list" aria-label={t('column.tasks', { name })} tabIndex={-1}
        data-drop-column={column.id} data-column-name={name} data-sorted={sort !== 'manual'}
        data-sorted-drop-target={sortedDropTarget || undefined}
      >
        {visibleCards.map((card, cardIndex) => {
          const change = activity?.get(card.path)
          return (
            <TaskCard
              key={card.path}
              boardId={board.id}
              locked={locked}
              manual={sort === 'manual'}
              columns={board.columns}
              columnCards={cards}
              onMove={onMove}
              onCopy={onCopy}
              onArchived={() => {
                onSaved()
                removalFocus()?.focus({ preventScroll: true })
              }}
              card={card}
              today={today}
              presentation={presentation}
              index={cardIndex}
              highlighted={card.id === highlightedId}
              dimmed={!!activeLinks && !activeLinks.has(card.id)}
              onShowLinks={onShowLinks}
              activity={change?.author && change.author === currentUser ? undefined : change}
              selected={card.id === selectedId}
              disabled={dragDisabled}
              placeholder={card.id === previewId}
              shift={dropIndex !== undefined && cardIndex >= dropIndex && card.id !== previewId}
              drop={cardIndex === dropIndex}
              instructionsId={instructionsId}
              onActivate={onActivateCard}
            />
          )
        })}
        <li className="drop-tail" role="presentation" aria-hidden="true" data-drop-line={dropIndex === count} />
        {!locked && (
          <li className="column-add-task">
            <button type="button" aria-haspopup="dialog" aria-label={t('column.addTaskBelow', { name })}
              onClick={(event) => setDialog({ kind: 'task', trigger: event.currentTarget })}>
              <PlusIcon /> {t('column.addTask')}
            </button>
          </li>
        )}
      </ul>
      {(onResize || previewWidth !== undefined) && <span
        className="board-resize"
        role="separator"
        tabIndex={0}
        aria-label={t('board.resize', { name })}
        aria-description={t('board.resizeHelp')}
        title={t('board.resizeHelp')}
        aria-orientation="vertical"
        aria-valuemin={minBoardColumnWidth}
        aria-valuemax={maxColumnWidth}
        aria-valuenow={shownWidth}
        aria-valuetext={t('table.width', { width: shownWidth })}
        onClick={(event) => event.stopPropagation()}
        onPointerDown={(event) => {
          if (!onResize || event.button !== 0 || resizeDrag.current) return
          event.preventDefault()
          resizeDrag.current = { pointer: event.pointerId, x: event.clientX, width, onStart: onResizeStart }
          setPreviewWidth(width)
          event.currentTarget.setPointerCapture(event.pointerId)
        }}
        onPointerMove={(event) => {
          const start = resizeDrag.current
          if (start?.pointer !== event.pointerId) return
          if (event.clientX !== start.x) {
            start.onStart?.()
            start.onStart = undefined
          }
          setPreviewWidth(clampBoardColumnWidth(start.width + event.clientX - start.x))
        }}
        onPointerUp={(event) => {
          const start = resizeDrag.current
          if (start?.pointer !== event.pointerId) return
          resizeDrag.current = null
          setPreviewWidth(undefined)
          resize(start.width + event.clientX - start.x)
        }}
        onLostPointerCapture={(event) => {
          if (resizeDrag.current?.pointer !== event.pointerId) return
          resizeDrag.current = null
          setPreviewWidth(undefined)
        }}
        onDoubleClick={() => resize(defaultBoardColumnWidth)}
        onKeyDown={(event) => {
          if (resizeDrag.current) return
          if (event.key === 'ArrowLeft' || event.key === 'ArrowRight') {
            event.preventDefault()
            resize(width + (event.key === 'ArrowLeft' ? -8 : 8))
          } else if (event.key === 'Enter') {
            event.preventDefault()
            resize(defaultBoardColumnWidth)
          }
        }}
      />}
      {sortDialog && (
        <EditorDialog trigger={sortDialog.trigger} title={t('board.sort.forColumn', { name })}
          submitLabel={t('common.save')} pendingLabel={t('common.saving')} submitDisabled={!onSortChange}
          onSubmit={async () => onSortChange?.(sortDialog.value)} onClose={() => setSortDialog(undefined)}>
          <BoardSortSelect value={sortDialog.value} inherit disabled={!onSortChange}
            onChange={(value) => setSortDialog({ ...sortDialog, value })} />
        </EditorDialog>
      )}
      {dialog?.kind === 'edit' && (
        <ColumnEditor board={board.id} column={column} trigger={dialog.trigger} onSaved={onSaved} onClose={() => setDialog(undefined)} />
      )}
      {dialog?.kind === 'task' && (
        <TaskEditor board={board} column={column} trigger={dialog.trigger} onCreated={onSaved} onClose={() => setDialog(undefined)} />
      )}
      {dialog?.kind === 'archive' && (
        <EditorDialog
          trigger={dialog.trigger}
          title={t('archive.confirmTitle')}
          description={t(cards.length === 1 ? 'archive.confirm.one' : 'archive.confirm.other', { count: cards.length, name })}
          submitLabel={t('column.menu.archiveAll')}
          pendingLabel={t('archive.archiving')}
          onSubmit={async () => {
            await archiveColumn(board.id, column.id)
            onSaved()
          }}
          onClose={() => setDialog(undefined)}
        />
      )}
      {dialog?.kind === 'delete' && (
        <EditorDialog
          trigger={dialog.trigger}
          title={t('column.deleteTitle')}
          // Say up front that tasks block the delete; the server still checks archived ones.
          description={cards.length > 0
            ? t(cards.length === 1 ? 'column.deleteBlocked.one' : 'column.deleteBlocked.other', { count: cards.length, name })
            : t('column.confirmDelete', { name })}
          submitLabel={t('column.delete')}
          pendingLabel={t('common.deleting')}
          submitDisabled={cards.length > 0}
          danger
          onSubmit={async () => {
            await deleteStatus(board.id, column.id)
            onSaved()
          }}
          onClose={() => setDialog(undefined)}
          afterSubmitFocus={removalFocus}
        />
      )}
    </section>
  )
}

export default function BoardView({
  board, query, hidden, cardFields, boardSort, columnSorts, onColumnSortChange, idDisplay, dateFormat, cardOpen, shortcutsEnabled, activityDisplay = 'highlight_and_label', membersForAvatars,
  highlightedId, activity, currentUser, locked, dragDisabled, onDragChange, onSaved, onHide, onMove, onOpenCard, removalFocus,
  revealedId, linkArrowSeconds, boardRef, columnWidths, fitWidth, onResize, onResizeStart,
}: {
  board: Board
  query: string
  hidden: string[]
  cardFields: CardField[]
  boardSort: BoardSort
  columnSorts?: Record<string, BoardSort | null>
  boardRef: RefObject<HTMLDivElement | null>
  columnWidths?: Record<string, number>
  fitWidth?: number
  onResizeStart?: () => void
  onResize?: (column: string, width: number) => void
  onColumnSortChange?: (column: string, sort: BoardSort | null) => void
  idDisplay?: TaskIdDisplay
  dateFormat?: DateFormat
  cardOpen?: CardOpen
  shortcutsEnabled: boolean
  activityDisplay?: ActivityDisplay
  membersForAvatars?: ReadonlyMap<string, BoardUser>
  revealedId?: string
  linkArrowSeconds: number
  highlightedId?: string
  activity?: ReadonlyMap<string, CardActivity>
  currentUser?: string | null
  locked: boolean
  dragDisabled: boolean
  onDragChange: (dragging: boolean) => void
  onSaved: (createdId?: string) => void
  onHide: (id: string) => void
  onMove: (move: CardMove) => Promise<void>
  onOpenCard: (id: string) => void
  removalFocus: () => HTMLElement | null
}) {
  const [addTrigger, setAddTrigger] = useState<HTMLButtonElement>()
  const [selectedId, setSelectedId] = useState<string | null>(null)
  const [linkSelection, setLinkSelection] = useState<{ id: string }>()
  const [fading, setFading] = useState(false)
  const fadeTimer = useRef<number | undefined>(undefined)
  const [copiedId, setCopiedId] = useState<string>()
  const [boardMessage, setBoardMessage] = useState<{ text: string; error?: boolean }>()
  const pasting = useRef(false)
  const presentation = { ...splitCardFields(cardFields), idDisplay, dateFormat, membersForAvatars }

  useEffect(() => {
    if (!boardMessage) return
    const timer = window.setTimeout(() => setBoardMessage(undefined), 4500)
    return () => window.clearTimeout(timer)
  }, [boardMessage])

  function copyFile(id: string) {
    setCopiedId(id)
    setBoardMessage({ text: t('card.readyToPaste', { id }) })
  }

  async function pasteFile(status: string) {
    if (!copiedId || locked || dragDisabled || pasting.current) return
    pasting.current = true
    try {
      const task = await copyTask(board.id, copiedId, status)
      onSaved(task.id)
      setBoardMessage({ text: t('card.pasteSuccess', { id: task.id }) })
    } catch (error) {
      setBoardMessage({ text: error instanceof Error ? error.message : t('card.pasteError'), error: true })
    } finally {
      pasting.current = false
    }
  }

  const hoveredColumn = useRef<string | undefined>(undefined)
  const pointerType = useRef('')
  const firstClick = useRef<string | null>(null)
  const instructionsId = useId()
  const disabled = locked || dragDisabled
  if (locked && addTrigger) setAddTrigger(undefined)
  const today = localDate()
  const { cardsByStatus, visibleCards } = useMemo(() => {
    const cardsByStatus = new Map<string, Card[]>()
    const visibleCards = new Map<string, Card[]>()
    const matches = createCardFilter(query, board.columns, today)
    for (const card of board.cards) {
      const cards = cardsByStatus.get(card.status)
      if (cards) cards.push(card)
      else cardsByStatus.set(card.status, [card])
      if (card.id !== revealedId && !matches(card)) continue
      const visible = visibleCards.get(card.status)
      if (visible) visible.push(card)
      else visibleCards.set(card.status, [card])
    }
    for (const [status, cards] of visibleCards) {
      const sort = parseBoardSort(columnSorts?.[status]) ?? boardSort
      visibleCards.set(status, sortBoardCards(cards, board.priorities, sort))
    }
    return { cardsByStatus, visibleCards }
  }, [board.cards, board.columns, board.priorities, boardSort, columnSorts, query, revealedId, today])
  const selectedLinks = useMemo(() => {
    const card = linkSelection && board.cards.find(({ id }) => id === linkSelection.id)
    if (!card || !linkArrowSeconds) return []
    const priorities = new Map<string, Card['priority']>()
    for (const [status, cards] of visibleCards) {
      if (!hidden.includes(status)) for (const { id, priority } of cards) priorities.set(id, priority)
    }
    return selectLinkArrows(card, new Set(priorities.keys())).map((arrow) => ({
      ...arrow, color: linkColor(priorities.get(arrow.from) ?? null, board),
    }))
  }, [board, hidden, linkArrowSeconds, linkSelection, visibleCards])
  const activeLinks = selectedLinks.length && !fading
    ? new Set(selectedLinks.flatMap(({ from, to }) => [from, to]))
    : undefined

  useEffect(() => {
    if (!linkSelection || !linkArrowSeconds) return
    function dismiss() {
      setFading(true)
      if (fadeTimer.current !== undefined) return
      fadeTimer.current = window.setTimeout(() => setLinkSelection(undefined), 180)
    }
    function dismissOnClick(event: MouseEvent) {
      if (event.target instanceof Element && !event.target.closest('.columns [data-card-id]')) dismiss()
    }
    function dismissOnEscape(event: KeyboardEvent) {
      if (event.key === 'Escape') dismiss()
    }
    const timer = window.setTimeout(dismiss, linkArrowSeconds * 1000)
    window.addEventListener('click', dismissOnClick, true)
    window.addEventListener('keydown', dismissOnEscape)
    return () => {
      window.clearTimeout(timer)
      window.clearTimeout(fadeTimer.current)
      fadeTimer.current = undefined
      window.removeEventListener('click', dismissOnClick, true)
      window.removeEventListener('keydown', dismissOnEscape)
    }
  }, [linkArrowSeconds, linkSelection])

  function showLinks(id: string) {
    if (!linkArrowSeconds) return
    setFading(false)
    setLinkSelection({ id })
  }

  const { preview, announcement, dragHandlers, updateAfterScroll, canOpenCard, resetPointerDrag } = useBoardDrag({
    boardRef,
    cards: board.cards,
    disabled,
    onDragChange,
    onDrop(id, origin, position) {
      if (hidden.includes(position.status) || visibleCards.get(origin.status)?.[origin.index]?.id !== id) return false
      const targetCards = visibleCards.get(position.status) ?? []
      if (position.index > targetCards.length - Number(position.status === origin.status)) return false
      const manual = (parseBoardSort(columnSorts?.[position.status]) ?? boardSort) === 'manual'
      const move = resolveCardMove(id, origin, position, cardsByStatus.get(position.status) ?? [], targetCards, manual)
      if (!move) {
        if (!manual) setBoardMessage({ text: t('board.sort.manualHint') })
        return false
      }
      void onMove(move)
      return true
    },
  })
  const draggedCard = preview && board.cards.find(({ id }) => id === preview.id)
  const draggedColumn = preview && board.columns.find(({ id }) => id === (preview.position?.status ?? preview.origin.status))

  useEffect(() => {
    function clipboardShortcut(event: KeyboardEvent) {
      if (event.key === 'Tab') hoveredColumn.current = undefined
      if (!shortcutsEnabled || event.defaultPrevented || event.repeat || !(event.ctrlKey || event.metaKey) ||
        event.altKey || event.shiftKey || preview || !(event.target instanceof Element) ||
        event.target.closest('input, textarea, select, [contenteditable], dialog, [popover]') ||
        document.querySelector('dialog[open], [popover]:popover-open') ||
        window.getSelection()?.toString()) return

      const focusedCard = event.target.closest<HTMLElement>('[data-card-id]')?.dataset.cardId
      const source = focusedCard ?? selectedId
      const key = event.key.toLowerCase()
      if (key === 'c' && source && board.cards.some(({ id }) => id === source)) {
        event.preventDefault()
        copyFile(source)
      }
      if (key === 'v' && copiedId && !disabled) {
        const status = hoveredColumn.current ?? event.target.closest<HTMLElement>('[data-column-id]')?.dataset.columnId
        if (status && !hidden.includes(status) && board.columns.some(({ id }) => id === status)) {
          event.preventDefault()
          void pasteFile(status)
        }
      }
    }

    window.addEventListener('keydown', clipboardShortcut)
    return () => window.removeEventListener('keydown', clipboardShortcut)
  })

  function activateCard(id: string, element: HTMLElement, clickCount: number) {
    if (!canOpenCard(clickCount > 0)) return

    const coarsePointer = matchMedia('(pointer: coarse)').matches
    const open = opensCard(clickCount, pointerType.current, coarsePointer, firstClick.current === id, cardOpen)
    firstClick.current = !open && clickCount === 1 ? id : null
    setSelectedId(id)
    if (clickCount > 0) showLinks(id)
    element.focus({ preventScroll: true })
    if (open) onOpenCard(id)
  }

  return (
    <DragDropProvider sensors={disabled ? [] : boardSensors} plugins={boardPlugins} {...dragHandlers}
      onDragStart={(event, manager) => {
        firstClick.current = null
        setLinkSelection(undefined)
        dragHandlers.onDragStart(event, manager)
      }}
    >
      <div className="board-surface">
        <div className="columns" ref={boardRef} role="region" aria-label={t('board.columns', { id: board.id })}
          data-activity-highlight={activityDisplay === 'highlight_and_label' || undefined}
          tabIndex={-1} data-dragging={preview !== null} onScrollCapture={updateAfterScroll}
          onPointerMove={(event) => {
            if (event.target instanceof Element) {
              hoveredColumn.current = event.target.closest<HTMLElement>('[data-column-id]')?.dataset.columnId
            }
          }}
          onPointerLeave={() => { hoveredColumn.current = undefined }}
          onPointerDownCapture={(event) => {
            pointerType.current = event.pointerType
            resetPointerDrag()
          }}
          onClick={(event) => {
            if (!canOpenCard(event.detail > 0) || !(event.target instanceof Element) ||
              event.target.closest('[data-card-id], button, dialog, [popover]')) return
            firstClick.current = null
            setSelectedId(null)
            event.target.closest<HTMLElement>('[data-column-id]')?.focus({ preventScroll: true })
          }}
        >
          {board.columns.map((column, index) => {
            if (hidden.includes(column.id)) return null
            const sortOverride = parseBoardSort(columnSorts?.[column.id])
            const manual = (sortOverride ?? boardSort) === 'manual'
            const dropPosition = preview?.position?.status === column.id ? preview.position : undefined
            return <BoardColumn
              key={column.id}
              board={board}
              column={column}
              width={fitWidth ?? (columnWidths && Object.hasOwn(columnWidths, column.id) ? columnWidths[column.id] : undefined)}
              onResizeStart={onResizeStart}
              onResize={onResize && ((width) => onResize(column.id, width))}
              index={index}
              cards={cardsByStatus.get(column.id) ?? []}
              visibleCards={visibleCards.get(column.id) ?? []}
              today={today}
              presentation={presentation}
              highlightedId={highlightedId}
              activeLinks={activeLinks}
              onShowLinks={linkArrowSeconds ? showLinks : undefined}
              activity={activityDisplay === 'off' ? undefined : activity}
              currentUser={currentUser}
              selectedId={selectedId}
              locked={locked}
              dragDisabled={disabled}
              previewId={preview?.id}
              dropIndex={manual && preview && dropPosition ? dropSlot(dropPosition, preview.origin) : undefined}
              sortedDropTarget={!manual && dropPosition !== undefined && preview?.origin.status !== column.id}
              sortOverride={sortOverride}
              boardSort={boardSort}
              onSortChange={onColumnSortChange && ((sort) => onColumnSortChange(column.id, sort))}
              instructionsId={instructionsId}
              onSaved={onSaved}
              onMove={onMove}
              onCopy={copyFile}
              onPaste={copiedId ? () => void pasteFile(column.id) : undefined}
              onActivateCard={activateCard}
              onHide={() => onHide(column.id)}
              removalFocus={removalFocus}
            />
          })}
          {!locked && (
            <button className="add-column" type="button" aria-haspopup="dialog" onClick={(event) => setAddTrigger(event.currentTarget)}>
              <PlusIcon /> {t('column.add')}
            </button>
          )}
          {!locked && addTrigger && <ColumnEditor board={board.id} trigger={addTrigger} onSaved={onSaved} onClose={() => setAddTrigger(undefined)} />}
        </div>
        {selectedLinks.length > 0 && <LinkArrows board={boardRef} arrows={selectedLinks} fading={fading} />}
      </div>
      {boardMessage && (
        <p className={`move-toast${boardMessage.error ? '' : ' info-toast'}`} role={boardMessage.error ? 'alert' : 'status'}>
          {boardMessage.text}
        </p>
      )}
      <DragOverlay className="drag-overlay" dropAnimation={null}>
        {draggedCard && (
          <div className="card drag-copy" aria-hidden="true">
            <CardContent card={draggedCard} column={draggedColumn ?? undefined} today={today} presentation={presentation} />
          </div>
        )}
      </DragOverlay>
      <p className="visually-hidden" id={instructionsId}>
        {t('board.dragInstructions')}
      </p>
      <p className="visually-hidden" role="status" aria-live="polite" aria-atomic="true">{announcement}</p>
      <p className="visually-hidden" role="status">
        {!fading && selectedLinks.map(({ from, to, kind, number }) =>
          t(kind === 'waiting' ? 'links.arrow.waiting' : 'links.arrow.next', { from, to, number })).join(' ')}
      </p>
    </DragDropProvider>
  )
}
