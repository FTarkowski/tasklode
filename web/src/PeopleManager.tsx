import { useEffect, useState } from 'react'
import { addPerson, changePerson, getPeople, removePerson } from './api.ts'
import type { BoardUser, PersonUsage } from './api.ts'
import EditorDialog from './EditorDialog.tsx'
import { PersonIcon } from './icons.tsx'
import { t } from './i18n/index.ts'
import './people.css'

export default function PeopleManager({ trigger, onClose }: {
  trigger: HTMLButtonElement
  onClose: () => void
}) {
  const [people, setPeople] = useState<PersonUsage[]>()
  const [error, setError] = useState<string>()
  const [refresh, setRefresh] = useState(0)
  const [action, setAction] = useState<{ kind: 'edit' | 'rename' | 'remove'; person: PersonUsage }>()
  const person = action?.person
  const rename = action?.kind === 'rename'
  const remove = action?.kind === 'remove'
  const count = person?.task_count ?? 0

  useEffect(() => {
    const controller = new AbortController()
    getPeople(controller.signal).then((people) => {
      if (!controller.signal.aborted) setPeople(people)
    }, (failure: unknown) => {
      if (!controller.signal.aborted) setError(failure instanceof Error ? failure.message : t('request.incomplete'))
    })
    return () => controller.abort()
  }, [refresh])

  function reload() {
    setPeople(undefined)
    setError(undefined)
    setRefresh((value) => value + 1)
  }

  const title = remove ? t('people.remove') : rename ? t('people.rename') : action ? t('people.edit') : t('people.manage')
  const description = person && (remove
    ? count ? t(count === 1 ? 'people.removeWarning.one' : 'people.removeWarning.other', { id: person.id, count })
      : t('people.removeUnused', { id: person.id })
    : rename ? t(count === 1 ? 'people.renameWarning.one' : 'people.renameWarning.other', { id: person.id, count })
      : person.id)

  return (
    <EditorDialog key={action?.kind ?? 'manage'} trigger={trigger} title={title} description={description}
      submitLabel={remove ? (count ? t('people.removeAndClear') : t('people.removeAction'))
        : rename ? t('people.rename') : action ? t('common.save') : t('people.add')}
      pendingLabel={t('common.saving')} danger={remove} submitDisabled={!people || Boolean(error)}
      onClose={action ? () => { setAction(undefined); reload() } : onClose}
      onSubmit={async (data) => {
        const id = String(data.get('id') ?? '').trim()
        if (person && remove) return removePerson(person.id, count > 0)
        if (person && rename) return changePerson(person.id, { id })
        const name = String(data.get('name') ?? '').trim() || null
        const kind: BoardUser['kind'] = data.get('kind') === 'agent' ? 'agent' : 'human'
        if (person) return changePerson(person.id, { name, kind })
        return addPerson({ id, name, kind })
      }}
    >
      {!action && (
        <>
          {error ? (
            <div className="people-error">
              <p className="editor-error" role="alert">{error}</p>
              <button type="button" onClick={reload}>{t('people.retry')}</button>
            </div>
          ) : !people ? <p role="status">{t('people.loading')}</p>
            : people.length === 0 ? <p>{t('people.empty')}</p> : (
              <ul className="area-list people-list">
                {people.map((person) => (
                  <li key={person.id}>
                    <div className="people-identity">
                      <span title={person.id}>{person.name ? t('people.nameWithId', { name: person.name, id: person.id }) : person.id}</span>
                      <span className="people-kind"><PersonIcon agent={person.kind === 'agent'} />
                        {t(person.kind === 'agent' ? 'people.agent' : 'people.human')}
                      </span>
                    </div>
                    <div className="people-count">{t(person.task_count === 1 ? 'people.taskCount.one' : 'people.taskCount.other', { count: person.task_count })}</div>
                    <div className="people-actions">
                      <button type="button" aria-label={t('people.editNamed', { id: person.id })}
                        onClick={() => setAction({ kind: 'edit', person })}>{t('card.menu.edit')}</button>
                      <button type="button" aria-label={t('people.renameNamed', { id: person.id })}
                        onClick={() => setAction({ kind: 'rename', person })}>{t('people.rename')}</button>
                      <button type="button" className="danger-action" aria-label={t('people.removeNamed', { id: person.id })}
                        onClick={() => setAction({ kind: 'remove', person })}>{t('people.removeAction')}</button>
                    </div>
                  </li>
                ))}
              </ul>
            )}
        </>
      )}
      {(!action || rename) && (
        <label className="editor-field">
          {t('people.id')}
          <input data-initial-focus name="id" required maxLength={61} placeholder={t('people.idHint')} defaultValue={person?.id} />
        </label>
      )}
      {!remove && !rename && (
        <>
          <label className="editor-field">
            {t('people.name')}
            <input data-initial-focus={Boolean(action) || undefined} name="name" maxLength={60} defaultValue={person?.name ?? ''} />
          </label>
          <label className="editor-field">
            {t('people.kind')}
            <select name="kind" defaultValue={person?.kind ?? 'human'}>
              <option value="human">{t('people.human')}</option>
              <option value="agent">{t('people.agent')}</option>
            </select>
          </label>
        </>
      )}
    </EditorDialog>
  )
}
