import MarkPicker from './MarkPicker.tsx'
import PriorityMark from './PriorityMark.tsx'
import { t } from './i18n/index.ts'

export default function PriorityPicker({ triggerId, priorities, value, onChange }: {
  triggerId: string
  priorities: string[]
  value: string
  onChange: (value: string) => void
}) {
  const none = t('common.none')
  const values = value && !priorities.includes(value) ? [value, ...priorities] : priorities
  return <MarkPicker triggerId={triggerId} label={t('field.priority')} value={value} onChange={onChange} options={[
    { value: '', label: none, mark: none },
    ...values.map((priority) => ({ value: priority, label: priority, mark: <PriorityMark priority={priority} /> })),
  ]} />
}
