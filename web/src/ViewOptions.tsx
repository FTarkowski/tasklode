import { useId } from 'react'
import { SettingsIcon } from './icons.tsx'
import { parseTableSort, tableFieldLabels, tableFields } from './tableSort.ts'
import type { TableSort } from './tableSort.ts'
import type { View } from './ViewTabs.tsx'

const tableOptions = tableFields.filter((field) => field !== 'id' && field !== 'title')
  .map((field) => ({ field, label: tableFieldLabels[field] }))
const boardOptions = [
  { field: 'area', label: 'Area' },
  ...tableOptions.filter(({ field }) => field !== 'status' && field !== 'updated'),
]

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
      <button className="view-options-trigger" type="button" popoverTarget={panelId} aria-label="View options">
        <SettingsIcon /> View
      </button>
      <section id={panelId} className="view-options" popover="auto" aria-labelledby={headingId}>
        <h2 id={headingId}>{view === 'board' ? 'Board view' : 'Table view'}</h2>
        <fieldset>
          <legend>Visible fields</legend>
          {options.map(({ field, label }) => (
            <label key={field}>
              <input type="checkbox" checked={!hiddenFields.includes(field)} onChange={() => onToggle(field)} />
              {label}
            </label>
          ))}
        </fieldset>
        {view === 'table' && (
          <label className="view-sort">
            Sort by
            <select value={sort ?? ''} onChange={(event) => onSortChange(parseTableSort(event.target.value))}>
              <option value="">Board order</option>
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
