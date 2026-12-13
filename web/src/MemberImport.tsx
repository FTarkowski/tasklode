import { useEffect, useState } from 'react'
import { getPeopleImport, importPeople } from './api.ts'
import type { UserImportCandidate } from './api.ts'
import { t } from './i18n/index.ts'
import SettingsForm from './SettingsForm.tsx'

export default function MemberImport({ disabled, onClose, onImported }: {
  disabled: boolean
  onClose: () => void
  onImported: () => void
}) {
  const [plan, setPlan] = useState<UserImportCandidate[]>()
  const [selected, setSelected] = useState<Set<string>>(new Set())
  const [error, setError] = useState('')
  const [revision, setRevision] = useState(0)

  useEffect(() => {
    const controller = new AbortController()
    getPeopleImport(controller.signal).then((people) => {
      if (controller.signal.aborted) return
      setPlan(people)
      setSelected(new Set(people.map(({ id }) => id)))
    }, (failure: unknown) => {
      if (!controller.signal.aborted) setError(failure instanceof Error ? failure.message : t('request.incomplete'))
    })
    return () => controller.abort()
  }, [revision])

  return (
    <SettingsForm title={t('people.importFromGit')} submitLabel={t('people.import')}
      disabled={disabled} submitDisabled={selected.size === 0} onClose={onClose}
      description={t('people.emailPrivacy')}
      onSubmit={async (data) => {
        const keep = new Set(data.getAll('keep_email'))
        await importPeople((plan ?? []).filter(({ id }) => selected.has(id)).map(({ id, name, email }) => ({
          id, name, email, keep_email: keep.has(id),
        })))
        onImported()
      }}>
      {error ? <p role="alert" className="editor-error">{error}{' '}
        <button type="button" onClick={() => {
          setError('')
          setRevision((value) => value + 1)
        }}>{t('people.retry')}</button>
      </p> : !plan ? <p role="status">{t('people.loadingAuthors')}</p>
        : plan.length === 0 ? <p>{t('people.noAuthors')}</p>
        : <ul className="member-import-list">{plan.map((person) => (
          <li key={person.id}>
            <label>
              <input type="checkbox" checked={selected.has(person.id)} onChange={(event) => {
                const next = new Set(selected)
                if (event.target.checked) next.add(person.id)
                else next.delete(person.id)
                setSelected(next)
              }} />
              <span>{person.name ? t('people.nameWithId', { name: person.name, id: person.id }) : person.id}
                {person.github && <small>{t('people.githubProfile', { login: person.github })}</small>}
              </span>
            </label>
            {person.email && <label>
              <input name="keep_email" type="checkbox" value={person.id} defaultChecked={person.noreply}
                disabled={!selected.has(person.id)} />
              <span>{t(person.noreply ? 'people.keepNoreply' : 'people.keepPersonalEmail', { email: person.email })}</span>
            </label>}
          </li>
        ))}</ul>}
    </SettingsForm>
  )
}
