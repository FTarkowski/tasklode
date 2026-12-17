import { useContext, useId, useRef } from 'react'
import type { ReactNode } from 'react'
import { SettingsNavigation } from './settingsNavigation.ts'
import { ChevronDownIcon } from './icons.tsx'
import { t } from './i18n/index.ts'

export default function AssigneePicker({ triggerId, value, children }: {
  triggerId: string; value?: string; children: ReactNode
}) {
  const id = useId()
  const trigger = useRef<HTMLButtonElement>(null)
  const options = useRef<HTMLDivElement>(null)
  const openSettings = useContext(SettingsNavigation)

  return (
    <>
      <button id={triggerId} ref={trigger} className="assignee-trigger" type="button" popoverTarget={id}
        aria-label={value ? t('assignee.current', { assignees: value }) : t('assignee.select')}>
        <span>{value ?? t('assignee.select')}</span>
        <ChevronDownIcon />
      </button>
      <div ref={options} id={id} className="assignee-options assignee-picker" popover="auto" role="group" aria-label={t('field.assignees')}>
        {children}
        <button type="button" className="manage-members-link" aria-haspopup="dialog"
          onClick={() => {
            options.current?.hidePopover()
            openSettings?.('members', trigger.current)
          }}>{t('people.manageLink')}</button>
      </div>
    </>
  )
}
