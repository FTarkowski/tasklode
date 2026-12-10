const dueDateFormat = new Intl.DateTimeFormat('en-US', {
  month: 'short',
  day: 'numeric',
  timeZone: 'UTC',
})

export default function DueDate({ due, today }: { due: string; today: string }) {
  const overdue = due < today
  const date = new Date(`${due}T00:00:00Z`)
  return (
    <span className={overdue ? 'overdue' : undefined}>
      {overdue && 'Overdue '}
      <time dateTime={due} title={due}>
        {Number.isFinite(date.getTime()) ? dueDateFormat.format(date) : due}
      </time>
    </span>
  )
}
