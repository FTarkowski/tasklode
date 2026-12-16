import { formatDate } from './cardDisplay.ts'
import type { DateFormat } from './cardDisplay.ts'
import { t } from './i18n/index.ts'

export default function DueDate({ due, today, format }: { due: string; today: string; format?: DateFormat }) {
  const overdue = due < today
  const label = formatDate(due, format)
  return (
    <span className={overdue ? 'due-date overdue' : 'due-date'}>
      <time dateTime={due} title={due}>
        {overdue ? t('date.overdue', { date: label }) : label}
      </time>
    </span>
  )
}
