import { createTask } from './api.ts'
import type { Board, BoardColumn } from './api.ts'
import AssigneePicker from './AssigneePicker.tsx'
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
  async function save(data: FormData) {
    const title = String(data.get('title')).trim()
    if (!title) throw new Error(t('task.titleRequired'))

    const priority = data.get('priority')?.toString()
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
      <label className="editor-field">
        {t('field.title')}
        <input data-initial-focus name="title" required />
      </label>
      {!!board.areas?.length && (
        <label className="editor-field">
          {t('field.area')}
          <select name="area" defaultValue="">
            <option value="">{t('common.none')}</option>
            {board.areas.map((area) => <option key={area} value={area}>{area}</option>)}
          </select>
        </label>
      )}
      {board.priorities.length > 0 && (
        <label className="editor-field">
          {t('field.priority')}
          <select name="priority" defaultValue="">
            <option value="">{t('common.none')}</option>
            {board.priorities.map((priority) => <option key={priority} value={priority}>{priority}</option>)}
          </select>
        </label>
      )}
      {board.users.length > 0 && (
        <fieldset>
          <legend>{t('field.assignees')}</legend>
          <AssigneePicker>
            {board.users.map(({ id }) => (
              <label key={id}><input type="checkbox" name="assignees" value={id} />{id}</label>
            ))}
          </AssigneePicker>
        </fieldset>
      )}
      <label className="editor-field">
        {t('field.tags')}
        <input name="tags" placeholder={t('task.tagsHint')} />
      </label>
      <label className="editor-field">
        {t('field.due')}
        <input name="due" type="date" />
      </label>
      <label className="editor-field">
        {t('field.description')}
        <textarea name="description" rows={3} />
      </label>
    </EditorDialog>
  )
}
