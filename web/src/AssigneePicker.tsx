import { useId } from 'react'
import type { ReactNode } from 'react'
import { ChevronDownIcon } from './icons.tsx'
import { t } from './i18n/index.ts'

export default function AssigneePicker({ value, children }: { value?: string; children: ReactNode }) {
  const id = useId()

  return (
    <>
      <button className="assignee-trigger" type="button" popoverTarget={id}
        aria-label={value ? t('assignee.current', { assignees: value }) : t('assignee.select')}>
        <span>{value ?? t('assignee.select')}</span>
        <ChevronDownIcon />
      </button>
      <div id={id} className="assignee-options assignee-picker" popover="auto" role="group" aria-label={t('field.assignees')}>
        {children}
      </div>
    </>
  )
}
