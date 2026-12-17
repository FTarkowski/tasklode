import { useEffect, useId, useRef, useState } from 'react'
import Field from './Field.tsx'
import { addPerson, changePerson, getPeople, removePerson } from './api.ts'
import type { BoardUser, PersonUsage } from './api.ts'
import ActionMenu from './ActionMenu.tsx'
import MemberAvatar from './MemberAvatar.tsx'
import MemberImport from './MemberImport.tsx'
import SettingsForm from './SettingsForm.tsx'
import { MoreIcon, PersonIcon, SearchIcon } from './icons.tsx'
import { t } from './i18n/index.ts'

export function MemberForm({ person, disabled, onClose, onSaved }: {
  person?: BoardUser
  disabled: boolean
  onClose: () => void
  onSaved: (id: string) => void
}) {
  const emailHelp = useId()
  return (
    <SettingsForm title={person ? t('people.edit') : t('people.add')} disabled={disabled}
      submitLabel={person ? t('common.save') : t('people.add')} onClose={onClose}
      onSubmit={async (data) => {
        const id = person?.id ?? String(data.get('id')).trim()
        const name = String(data.get('name')).trim() || null
        const email = String(data.get('email')).trim() || null
        const kind = data.get('kind') === 'agent' ? 'agent' : 'human'
        const github = String(data.get('github')).trim() || null
        const gitlab = String(data.get('gitlab')).trim() || null
        if (person) await changePerson(id, { name, email, kind, github, gitlab })
        else await addPerson({ id, name, email, kind, github, gitlab })
        onSaved(id)
      }}>
      {!person && <Field label={t('people.id')}>
        {(controlId) => <input id={controlId} name="id" required maxLength={61} placeholder={t('people.idHint')} />}
      </Field>}
      <Field label={t('people.name')}>
        {(controlId) => <input id={controlId} name="name" maxLength={60} defaultValue={person?.name ?? ''} />}
      </Field>
      <Field label={t('people.emailOptional')}>
        {(controlId) => <input id={controlId} name="email" type="email" maxLength={254} defaultValue={person?.email ?? ''} aria-describedby={emailHelp} />}
      </Field>
      <p className="settings-meta" id={emailHelp}>{t('people.emailPrivacy')}</p>
      <Field label={t('people.githubOptional')}>
        {(controlId) => <input id={controlId} name="github" autoCapitalize="none" spellCheck={false} maxLength={39} defaultValue={person?.github ?? ''} />}
      </Field>
      <Field label={t('people.gitlabOptional')}>
        {(controlId) => <input id={controlId} name="gitlab" autoCapitalize="none" spellCheck={false} maxLength={255} defaultValue={person?.gitlab ?? ''} />}
      </Field>
      <fieldset className="member-kind-picker">
        <legend>{t('people.kind')}</legend>
        {(['human', 'agent'] as const).map((kind) => (
          <label key={kind}>
            <input type="radio" name="kind" value={kind} defaultChecked={(person?.kind ?? 'human') === kind} />
            <PersonIcon agent={kind === 'agent'} />
            {t(kind === 'agent' ? 'people.agent' : 'people.human')}
          </label>
        ))}
      </fieldset>
    </SettingsForm>
  )
}

type Action = { kind: 'add' | 'import' } | { kind: 'edit' | 'rename' | 'remove'; person: PersonUsage }

export default function PeopleManager({ disabled, refresh, showAvatars, memberLink, onFilter, onChanged }: {
  disabled: boolean
  refresh: string | undefined
  showAvatars: boolean
  memberLink: (id: string) => string
  onFilter: (id: string) => void
  onChanged: (id?: string, replacement?: string) => void
}) {
  const [people, setPeople] = useState<PersonUsage[]>()
  const [error, setError] = useState('')
  const [revision, setRevision] = useState(0)
  const [action, setAction] = useState<Action>()
  const [search, setSearch] = useState('')
  const [kind, setKind] = useState('all')
  const addButton = useRef<HTMLButtonElement>(null)
  const trigger = useRef<HTMLButtonElement | null>(null)
  const person = action && 'person' in action ? action.person : undefined
  const rename = action?.kind === 'rename'
  const remove = action?.kind === 'remove'
  const count = person?.task_count ?? 0

  useEffect(() => {
    const controller = new AbortController()
    getPeople(controller.signal).then((people) => {
      if (controller.signal.aborted) return
      setPeople(people)
      setError('')
    }, (failure: unknown) => {
      if (!controller.signal.aborted) setError(failure instanceof Error ? failure.message : t('request.incomplete'))
    })
    return () => controller.abort()
  }, [revision, refresh])

  function close() {
    setAction(undefined)
    if (trigger.current?.isConnected) trigger.current.focus({ preventScroll: true })
    else addButton.current?.focus({ preventScroll: true })
  }

  function saved(id?: string, replacement?: string) {
    onChanged(id, replacement)
    setRevision((value) => value + 1)
  }

  const match = search.trim().toLowerCase()
  const result = people?.filter((person) => (kind === 'all' || person.kind === kind)
    && [person.id, person.name, person.email, person.github, person.gitlab].some((value) => value?.toLowerCase().includes(match)))

  return (
    <>
      <div className="settings-tools">
        <div className="filter-bar">
          <SearchIcon />
          <input type="search" aria-label={t('people.search')} placeholder={t('people.search')}
            value={search} onChange={(event) => setSearch(event.target.value)} />
        </div>
        <select aria-label={t('people.kind')} value={kind} onChange={(event) => setKind(event.target.value)}>
          <option value="all">{t('people.all')}</option>
          <option value="human">{t('people.humans')}</option>
          <option value="agent">{t('people.agents')}</option>
        </select>
        <button ref={addButton} type="button" disabled={disabled} onClick={(event) => {
          trigger.current = event.currentTarget
          setAction({ kind: 'add' })
        }}>{t('people.add')}</button>
        <button type="button" disabled={disabled} onClick={(event) => open(event.currentTarget, { kind: 'import' })}>
          {t('people.importFromGit')}
        </button>
      </div>
      {action?.kind === 'import' && <MemberImport disabled={disabled} onClose={close} onImported={() => saved()} />}
      <div className={action && action.kind !== 'import' ? 'settings-split' : undefined}>
        <div className="member-table-wrap">
          {error && <p role="alert" className="editor-error">{error}
            {' '}<button type="button" onClick={() => setRevision((value) => value + 1)}>{t('people.retry')}</button>
          </p>}
          {!people ? !error && <p role="status">{t('people.loading')}</p>
            : !people.length ? <p>{t('people.empty')}</p>
            : !result?.length ? <p>{t('people.noMatches')}</p> : (
              <table className="member-table" aria-label={t('settings.members')}>
                <thead><tr>
                  <th scope="col"><span className="visually-hidden">{t('people.kind')}</span></th>
                  <th scope="col">{t('column.id')}</th>
                  <th scope="col">{t('column.name')}</th>
                  <th scope="col">{t('people.email')}</th>
                  <th scope="col">{t('people.kind')}</th>
                  <th scope="col">{t('people.tasks')}</th>
                  <th scope="col"><span className="visually-hidden">{t('people.actions')}</span></th>
                </tr></thead>
                <tbody>{result.map((member) => (
                  <tr key={member.id}>
                    <td>{showAvatars && (member.github || member.gitlab)
                      ? <MemberAvatar member={member} />
                      : <PersonIcon agent={member.kind === 'agent'} />}</td>
                    <th scope="row"><code>{member.id}</code></th>
                    <td>
                      {member.name || t('common.none')}
                      {(member.github || member.gitlab) && <div className="member-profiles">
                        {member.github && <a href={`https://github.com/${encodeURIComponent(member.github)}`}
                          target="_blank" rel="noopener noreferrer">{t('people.githubProfile', { login: member.github })}</a>}
                        {member.gitlab && <a href={`https://gitlab.com/${encodeURIComponent(member.gitlab)}`}
                          target="_blank" rel="noopener noreferrer">{t('people.gitlabProfile', { login: member.gitlab })}</a>}
                      </div>}
                    </td>
                    <td>{member.email || t('common.none')}</td>
                    <td>{t(member.kind === 'agent' ? 'people.agent' : 'people.human')}</td>
                    <td><a href={memberLink(member.id)} onClick={(event) => {
                      if (event.ctrlKey || event.metaKey || event.shiftKey || event.altKey) return
                      event.preventDefault()
                      onFilter(member.id)
                    }}>{t(member.task_count === 1 ? 'people.taskCount.one' : 'people.taskCount.other', { count: member.task_count })}</a></td>
                    <td>{!disabled && <ActionMenu className="icon-button"
                      label={t('people.actionsFor', { id: member.id })} groups={[{ actions: [
                        { label: t('card.menu.edit'), run: (button) => open(button, { kind: 'edit', person: member }) },
                        { label: t('people.rename'), run: (button) => open(button, { kind: 'rename', person: member }) },
                        { label: t('people.removeAction'), danger: true, run: (button) => open(button, { kind: 'remove', person: member }) },
                      ] }]}>
                      <MoreIcon />
                    </ActionMenu>}</td>
                  </tr>
                ))}</tbody>
              </table>
            )}
        </div>
        {action && (rename || remove) && person && (
          <SettingsForm key={JSON.stringify([action.kind, person.id])}
            title={remove ? t('people.remove') : t('people.rename')} disabled={disabled}
            description={remove ? count ? t(count === 1 ? 'people.removeWarning.one' : 'people.removeWarning.other', { id: person.id, count })
              : t('people.removeUnused', { id: person.id })
              : t(count === 1 ? 'people.renameWarning.one' : 'people.renameWarning.other', { id: person.id, count })}
            submitLabel={remove ? count ? t('people.removeAndClear') : t('people.removeAction') : t('people.rename')}
            danger={remove} onClose={close} onSubmit={async (data) => {
              if (remove) {
                await removePerson(person.id, count > 0)
                saved(person.id)
              } else {
                const id = String(data.get('id')).trim()
                await changePerson(person.id, { id })
                saved(person.id, id)
              }
            }}>
            {rename && <Field label={t('people.id')}>
              {(controlId) => <input id={controlId} name="id" required maxLength={61} defaultValue={person.id} />}
            </Field>}
          </SettingsForm>
        )}
        {(action?.kind === 'add' || action?.kind === 'edit') && (
          <MemberForm key={person?.id ?? ''} person={person} disabled={disabled} onClose={close} onSaved={() => saved()} />
        )}
      </div>
    </>
  )

  function open(button: HTMLButtonElement, next: Action) {
    trigger.current = button
    setAction(next)
  }
}
