import { useId, useLayoutEffect, useRef, useState } from 'react'
import Field from './Field.tsx'
import type { Preferences } from './api.ts'
import { defaultBoardColumnWidth, maxColumnWidth, minBoardColumnWidth } from './columnWidths.ts'
import BoardSortSelect from './BoardSortSelect.tsx'
import type { BoardSort } from './boardSort.ts'
import MarkPicker from './MarkPicker.tsx'
import PriorityMark from './PriorityMark.tsx'
import StatusMark from './StatusMark.tsx'
import { ChevronDownIcon, SettingsIcon } from './icons.tsx'
import { parseTableSort, tableFieldLabels, tableFields } from './tableSort.ts'
import type { TableField, TableSort } from './tableSort.ts'
import type { View } from './ViewTabs.tsx'
import { t } from './i18n/index.ts'
import { allCardFields, moveField } from './viewFields.ts'
import type { CardField, TaskIdDisplay } from './viewFields.ts'

function fieldMark(field: string, label: string) {
  if (field === 'status') return <StatusMark name={label} />
  if (field === 'priority') return <PriorityMark priority={label} />
  return label
}

export default function ViewOptions({
  fitColumns, columnWidth, onFitColumnsChange, onColumnWidthChange,
  view, cardFields, tableOrder, hiddenFields, idDisplay, sort, boardSort, disabled, error, onRetry, onChange, onToggleTableField, onSortChange, onBoardSortChange,
}: {
  fitColumns: boolean
  columnWidth: number
  onFitColumnsChange: (fit: boolean) => void
  onColumnWidthChange: (width: number) => void
  view: View
  cardFields: CardField[]
  tableOrder: TableField[]
  hiddenFields: string[]
  idDisplay?: TaskIdDisplay
  sort: TableSort
  boardSort: BoardSort
  disabled: boolean
  error: string
  onRetry: () => void
  onChange: (patch: Preferences) => void
  onToggleTableField: (field: TableField) => void
  onSortChange: (sort: TableSort) => void
  onBoardSortChange: (sort: BoardSort) => void
}) {
  const panelId = useId()
  const headingId = useId()
  const [announcement, setAnnouncement] = useState('')
  const restoreFocus = useRef<HTMLElement | null>(null)
  const orderedCardFields = [...cardFields, ...allCardFields.filter((field) => !cardFields.includes(field))]
  const options = view === 'board' ? orderedCardFields : tableOrder

  useLayoutEffect(() => {
    restoreFocus.current?.focus({ preventScroll: true })
    restoreFocus.current?.scrollIntoView({ block: 'nearest', inline: 'nearest' })
    restoreFocus.current = null
  }, [cardFields, tableOrder])

  function reorder(index: number, step: -1 | 1, label: string, button: HTMLButtonElement) {
    const fields = view === 'board' ? cardFields : tableOrder
    const next = index + step
    if (next < 0 || next >= fields.length || index >= fields.length) return
    if (document.activeElement === button) restoreFocus.current = button
    onChange(view === 'board'
      ? { card_fields: moveField(cardFields, index, step) }
      : { table_column_order: moveField(tableOrder, index, step) })
    setAnnouncement(t('view.fieldMoved', { field: label, position: next + 1 }))
  }

  return (
    <>
      <button className="view-options-trigger" type="button" popoverTarget={panelId} aria-label={t('view.options')}>
        <SettingsIcon /> {t('view.label')}
      </button>
      <section id={panelId} className="view-options" popover="auto" aria-labelledby={headingId}>
        <h2 id={headingId}>{view === 'board' ? t('view.boardTitle') : t('view.tableTitle')}</h2>
        {view === 'board' && <BoardSortSelect value={boardSort} disabled={disabled}
          onChange={(sort) => onBoardSortChange(sort ?? 'manual')} />}
        {view === 'board' && (
          <fieldset className="view-widths" disabled={disabled}>
            <label className="view-fit-columns">
              <input type="checkbox" checked={fitColumns}
                onChange={(event) => onFitColumnsChange(event.currentTarget.checked)} />
              {t('view.fitColumns')}
            </label>
            <Field className="view-column-width" label={t('view.columnWidth')}>
              {(controlId) => <input id={controlId} type="range" min={minBoardColumnWidth} max={maxColumnWidth} value={columnWidth}
                aria-valuetext={t('table.width', { width: columnWidth })}
                onChange={(event) => onColumnWidthChange(event.currentTarget.valueAsNumber)} />}
            </Field>
            <button type="button" onClick={() => onColumnWidthChange(defaultBoardColumnWidth)}>
              {t('view.resetWidths')}
            </button>
          </fieldset>
        )}
        {view === 'table' && (
          <Field className="view-sort" label={t('view.sortBy')}>
            {(controlId) => <MarkPicker triggerId={controlId} label={t('view.sortBy')} value={sort ?? ''} onChange={(value) => onSortChange(parseTableSort(value))}
              options={[
                { value: '', label: t('view.boardOrder'), mark: t('view.boardOrder') },
                ...tableFields.flatMap((field) => [false, true].map((descending) => {
                  const value = descending ? `-${field}` : field
                  const label = t(descending ? 'view.sortDescending' : 'view.sortAscending', { field: tableFieldLabels[field] })
                  return { value, label, mark: fieldMark(field, label) }
                })),
              ]} />}
          </Field>
        )}
        <fieldset disabled={disabled}>
          <legend>{view === 'board' ? t('view.cardFields') : t('view.tableColumns')}</legend>
          {options.map((field, index) => {
            const label = field === 'updated_by' ? t('field.updatedBy') : tableFieldLabels[field]
            const cardVisible = index < cardFields.length
            const isTitle = field === 'title'
            const canMove = view === 'table' || cardVisible
            const count = view === 'table' ? tableOrder.length : cardFields.length
            return (
              <div className="view-field" key={field}>
                <label>
                  <input type="checkbox" disabled={isTitle}
                    checked={view === 'board' ? cardVisible : isTitle || !hiddenFields.includes(field)}
                    onChange={(event) => {
                      if (view === 'table') {
                        onToggleTableField(tableOrder[index])
                      } else {
                        if (document.activeElement === event.currentTarget) restoreFocus.current = event.currentTarget
                        onChange({ card_fields: cardVisible
                          ? cardFields.filter((item) => item !== field)
                          : [...cardFields, orderedCardFields[index]] })
                      }
                    }} />
                  {fieldMark(field, label)}
                </label>
                {([-1, 1] as const).map((step) => {
                  const unavailable = index + step < 0 || index + step >= count
                  const action = t(step === -1 ? 'view.moveFieldUp' : 'view.moveFieldDown', { field: label })
                  return (
                    <button key={step} type="button" className="icon-button view-field-move" data-up={step === -1}
                      disabled={!canMove} aria-disabled={unavailable || undefined} aria-label={action} title={action}
                      onClick={(event) => reorder(index, step, label, event.currentTarget)}>
                      <ChevronDownIcon />
                    </button>
                  )
                })}
              </div>
            )
          })}
        </fieldset>
        <p className="visually-hidden" role="status">{announcement}</p>
        <Field className="view-sort" label={t('view.taskIdDisplay')}>
          {(controlId) => <select id={controlId} value={idDisplay ?? 'short'} disabled={disabled}
            onChange={(event) => onChange({ task_id_display: event.currentTarget.value === 'full' ? 'full' : 'short' })}>
            <option value="short">{t('view.taskIdShort')}</option>
            <option value="full">{t('view.taskIdFull')}</option>
          </select>}
        </Field>
        {error && <p className="view-sort error" role="alert">
          {error}
          <button type="button" onClick={onRetry}>{t('people.retry')}</button>
        </p>}
      </section>
    </>
  )
}
