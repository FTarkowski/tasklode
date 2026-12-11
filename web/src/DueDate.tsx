import { t, locale } from './i18n/index.ts'

const dueDateFormat = new Intl.DateTimeFormat(locale, {
  month: 'short',
  day: 'numeric',
  timeZone: 'UTC',
})

export default function DueDate({ due, today }: { due: string; today: string }) {
  const overdue = due < today
  const date = new Date(`${due}T00:00:00Z`)
  const label = Number.isFinite(date.getTime()) ? dueDateFormat.format(date) : due
  return (
    <span className={overdue ? 'overdue' : undefined}>
      <time dateTime={due} title={due}>
        {overdue ? t('date.overdue', { date: label }) : label}
      </time>
    </span>
  )
}
