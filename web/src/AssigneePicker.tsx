import { useId, useRef, useState } from 'react'
import { createPortal } from 'react-dom'
import PeopleManager from './PeopleManager.tsx'
import type { ReactNode } from 'react'
import { ChevronDownIcon } from './icons.tsx'
import { t } from './i18n/index.ts'

export default function AssigneePicker({ value, children }: { value?: string; children: ReactNode }) {
  const id = useId()
  const trigger = useRef<HTMLButtonElement>(null)
  const options = useRef<HTMLDivElement>(null)
  const [manager, setManager] = useState<HTMLButtonElement>()

  return (
    <>
      <button ref={trigger} className="assignee-trigger" type="button" popoverTarget={id}
        aria-label={value ? t('assignee.current', { assignees: value }) : t('assignee.select')}>
        <span>{value ?? t('assignee.select')}</span>
        <ChevronDownIcon />
      </button>
      <div ref={options} id={id} className="assignee-options assignee-picker" popover="auto" role="group" aria-label={t('field.assignees')}>
        {children}
        <button type="button" className="manage-people-link" aria-haspopup="dialog"
          onClick={() => {
            options.current?.hidePopover()
            trigger.current?.focus({ preventScroll: true })
            if (trigger.current) setManager(trigger.current)
          }}>{t('people.manageLink')}</button>
      </div>
      {manager && createPortal(<PeopleManager trigger={manager} onClose={() => setManager(undefined)} />, document.body)}
    </>
  )
}
