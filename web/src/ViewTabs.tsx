import { BoardIcon, TableIcon } from './icons.tsx'
import { t } from './i18n/index.ts'

const views = [
  { value: 'board', label: t('view.board'), Icon: BoardIcon },
  { value: 'table', label: t('view.table'), Icon: TableIcon },
] as const

export type View = (typeof views)[number]['value']

export default function ViewTabs({ id, view, onChange }: { id: string; view: View; onChange: (view: View) => void }) {
  return (
    <div className="view-tabs" role="tablist" aria-label={t('view.tabs')}>
      {views.map(({ value, label, Icon }, index) => (
        <button
          key={value}
          id={`${id}-${value}-tab`}
          type="button"
          role="tab"
          aria-selected={value === view}
          aria-controls={`${id}-${value}-panel`}
          tabIndex={value === view ? 0 : -1}
          onClick={() => onChange(value)}
          onKeyDown={(event) => {
            let next: View
            switch (event.key) {
              case 'ArrowLeft':
              case 'ArrowRight':
                next = views[1 - index].value
                break
              case 'Home':
                next = 'board'
                break
              case 'End':
                next = 'table'
                break
              default:
                return
            }
            event.preventDefault()
            onChange(next)
            document.getElementById(`${id}-${next}-tab`)?.focus()
          }}
        >
          <Icon /> {label}
        </button>
      ))}
    </div>
  )
}
