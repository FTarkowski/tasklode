import { useId } from 'react'
import MarkPicker from './MarkPicker.tsx'
import PriorityMark from './PriorityMark.tsx'
import StatusMark from './StatusMark.tsx'
import { SettingsIcon } from './icons.tsx'
import { parseTableSort, tableFieldLabels, tableFields } from './tableSort.ts'
import type { TableSort } from './tableSort.ts'
import type { View } from './ViewTabs.tsx'
import { t } from './i18n/index.ts'

const tableOptions = tableFields.filter((field) => field !== 'id' && field !== 'title')
  .map((field) => ({ field, label: tableFieldLabels[field] }))
const boardOptions = tableOptions.filter(({ field }) => field !== 'status' && field !== 'updated')

function fieldMark(field: string, label: string) {
  if (field === 'status') return <StatusMark name={label} />
  if (field === 'priority') return <PriorityMark priority={label} />
  return label
}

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
              {fieldMark(field, label)}
            </label>
          ))}
        </fieldset>
        {view === 'table' && (
          <div className="view-sort">
            {t('view.sortBy')}
            <MarkPicker label={t('view.sortBy')} value={sort ?? ''} onChange={(value) => onSortChange(parseTableSort(value))}
              options={[
                { value: '', label: t('view.boardOrder'), mark: t('view.boardOrder') },
                ...tableFields.flatMap((field) => [false, true].map((descending) => {
                  const value = descending ? `-${field}` : field
                  const label = t(descending ? 'view.sortDescending' : 'view.sortAscending', { field: tableFieldLabels[field] })
                  return { value, label, mark: fieldMark(field, label) }
                })),
              ]} />
          </div>
        )}
      </section>
    </>
  )
}
