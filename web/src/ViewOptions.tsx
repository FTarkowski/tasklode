import { useId } from 'react'
import { SettingsIcon } from './icons.tsx'
import { parseTableSort, tableFieldLabels, tableFields } from './tableSort.ts'
import type { TableSort } from './tableSort.ts'
import type { View } from './ViewTabs.tsx'
import { t } from './i18n/index.ts'

const tableOptions = tableFields.filter((field) => field !== 'id' && field !== 'title')
  .map((field) => ({ field, label: tableFieldLabels[field] }))
const boardOptions = tableOptions.filter(({ field }) => field !== 'status' && field !== 'updated')

export default function ViewOptions({ view, hiddenFields, sort, onToggle, onSortChange }: {
  view: View
  hiddenFields: string[]
  sort: TableSort
  onToggle: (field: string) => void
  onSortChange: (sort: TableSort) => void
}) {
  const panelId = useId()
  const headingId = useId()
  const options = view === 'board' ? boardOptions : tableOptions

  return (
    <>
      <button className="view-options-trigger" type="button" popoverTarget={panelId} aria-label={t('view.options')}>
        <SettingsIcon /> {t('view.label')}
      </button>
      <section id={panelId} className="view-options" popover="auto" aria-labelledby={headingId}>
        <h2 id={headingId}>{view === 'board' ? t('view.boardTitle') : t('view.tableTitle')}</h2>
        <fieldset>
          <legend>{t('view.visibleFields')}</legend>
          {options.map(({ field, label }) => (
            <label key={field}>
              <input type="checkbox" checked={!hiddenFields.includes(field)} onChange={() => onToggle(field)} />
              {label}
            </label>
          ))}
        </fieldset>
        {view === 'table' && (
          <label className="view-sort">
            {t('view.sortBy')}
            <select value={sort ?? ''} onChange={(event) => onSortChange(parseTableSort(event.target.value))}>
              <option value="">{t('view.boardOrder')}</option>
              {tableFields.map((field) => (
                <optgroup key={field} label={tableFieldLabels[field]}>
                  <option value={field}>{tableFieldLabels[field]} ↑</option>
                  <option value={`-${field}`}>{tableFieldLabels[field]} ↓</option>
                </optgroup>
              ))}
            </select>
          </label>
        )}
      </section>
    </>
  )
}
