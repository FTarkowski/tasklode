import { useId, useState } from 'react'
import Field from './Field.tsx'
import { createTask } from './api.ts'
import type { Board, BoardColumn } from './api.ts'
import AssigneePicker from './AssigneePicker.tsx'
import PriorityPicker from './PriorityPicker.tsx'
import EditorDialog from './EditorDialog.tsx'
import { t } from './i18n/index.ts'

export default function TaskEditor({
  board, column, trigger, onCreated, onClose,
}: {
  board: Board
  column: BoardColumn
  trigger: HTMLButtonElement
  onCreated: (id: string) => void
  onClose: () => void
}) {
  const [priority, setPriority] = useState('')
  const fieldsId = useId()
  const areas = board.areas

  async function save(data: FormData) {
    const title = String(data.get('title')).trim()
    if (!title) throw new Error(t('task.titleRequired'))

    const area = data.get('area')?.toString()
    const assignees = data.getAll('assignees').map(String)
    const tags = String(data.get('tags')).split(',').map((tag) => tag.trim()).filter(Boolean)
    const due = data.get('due')?.toString()
    const description = data.get('description')?.toString()
    const task = await createTask(board.id, {
      title,
      status: column.id,
      area: area || undefined,
      priority: priority || undefined,
      assignees: assignees.length ? assignees : undefined,
      tags: tags.length ? tags : undefined,
      due: due || undefined,
      description: description?.trim() ? description : undefined,
    })
    onCreated(task.id)
  }

  return (
    <EditorDialog
      trigger={trigger}
      title={t('task.new')}
      submitLabel={t('task.create')}
      pendingLabel={t('task.creating')}
      onSubmit={save}
      onClose={onClose}
    >
      <Field label={t('field.title')}>
        {(controlId) => <input id={controlId} data-initial-focus name="title" required />}
      </Field>
      {!!areas?.length && (
        <Field label={t('field.area')}>
          {(controlId) => <select id={controlId} name="area" defaultValue="">
            <option value="">{t('common.none')}</option>
            {areas.map((area) => <option key={area} value={area}>{area}</option>)}
          </select>}
        </Field>
      )}
      {board.priorities.length > 0 && (
        <fieldset>
          <legend><label htmlFor={`${fieldsId}-priority`}>{t('field.priority')}</label></legend>
          <PriorityPicker triggerId={`${fieldsId}-priority`} priorities={board.priorities} value={priority} onChange={setPriority} />
        </fieldset>
      )}
      <fieldset>
        <legend><label htmlFor={`${fieldsId}-assignees`}>{t('field.assignees')}</label></legend>
        <AssigneePicker triggerId={`${fieldsId}-assignees`}>
          {board.users.map(({ id, name }) => (
            <label key={id}><input type="checkbox" name="assignees" value={id} />{name ? t('people.nameWithId', { name, id }) : id}</label>
          ))}
        </AssigneePicker>
      </fieldset>
      <Field label={t('field.tags')}>
        {(controlId) => <input id={controlId} name="tags" placeholder={t('task.tagsHint')} />}
      </Field>
      <Field label={t('field.due')}>
        {(controlId) => <input id={controlId} name="due" type="date" />}
      </Field>
      <Field label={t('field.description')}>
        {(controlId) => <textarea id={controlId} name="description" rows={3} />}
      </Field>
    </EditorDialog>
  )
}
