import Field from './Field.tsx'
import { boardSortFields, parseBoardSort } from './boardSort.ts'
import type { BoardSort, BoardSortField } from './boardSort.ts'
import { t } from './i18n/index.ts'

const labels: Record<BoardSortField, string> = {
  priority: t('field.priority'),
  due: t('board.sort.dueDate'),
  created: t('field.created'),
  updated: t('field.updated'),
  id: t('field.number'),
  title: t('field.title'),
}

export default function BoardSortSelect({ value, inherit, disabled, onChange }: {
  value: BoardSort | null
  inherit?: boolean
  disabled?: boolean
  onChange: (value: BoardSort | null) => void
}) {
  return (
    <Field className={inherit ? 'editor-field' : 'view-sort'} label={t('board.sort.label')}>
      {(controlId) => <select id={controlId} value={value ?? ''} disabled={disabled} data-initial-focus={inherit || undefined}
        onChange={(event) => onChange(parseBoardSort(event.currentTarget.value))}>
        {inherit && <option value="">{t('board.sort.sameAsView')}</option>}
        <option value="manual">{t('board.sort.manual')}</option>
        {boardSortFields.flatMap((field) => [field, `-${field}`].map((sort) => (
          <option key={sort} value={sort}>
            {t(sort === field ? 'board.sort.ascending' : 'board.sort.descending', { field: labels[field] })}
          </option>
        )))}
      </select>}
    </Field>
  )
}
