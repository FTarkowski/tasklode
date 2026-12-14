import { useId, useRef, useState } from 'react'
import type { Board, LinkChange, LinkTask, TaskDetails } from './api.ts'
import { CloseIcon } from './icons.tsx'
import { t } from './i18n/index.ts'

type Group = LinkChange['kind'] | 'blocks' | 'previous_steps'

export default function LinkedTasks({ board, task, locked, navigate, save, feedback }: {
  board: Board
  task: TaskDetails
  locked: boolean
  navigate: (target: LinkTask) => void
  save: (owner: Pick<LinkTask, 'board' | 'id' | 'version'>, change: LinkChange, afterSave?: () => void) => void
  feedback: React.ReactNode
}) {
  const groups = {
    blocked_by: t('links.waiting'),
    blocks: t('links.blocks'),
    next_steps: t('links.next'),
    previous_steps: t('links.previous'),
  }
  const heading = useId()
  const inputRef = useRef<HTMLInputElement>(null)
  const [group, setGroup] = useState<Group>('blocked_by')
  const [query, setQuery] = useState('')
  const tasks = board.link_tasks
  const byId = new Map(tasks.map((target) => [target.id, target]))
  const search = query.trim().toLowerCase().replace(/^#(?=\d+$)/, '')
  const matches = search ? tasks.filter((target) => target.id !== task.id &&
    !task[group]?.includes(target.id) &&
    (target.id.toLowerCase().includes(search) || target.title.toLowerCase().includes(search))) : []
  const exact = matches.find((target) => target.id.toLowerCase() === search) ?? (matches.length === 1 ? matches[0] : undefined)

  function change(relation: Group, id: string, remove: boolean) {
    const reverse = relation === 'blocks' || relation === 'previous_steps'
    const owner = reverse ? byId.get(id) : { board: board.id, id: task.id, version: task.version }
    if (!owner) return
    save(owner, {
      kind: relation === 'next_steps' || relation === 'previous_steps' ? 'next_steps' : 'blocked_by',
      ids: [reverse ? task.id : id],
      remove,
    }, () => {
      if (!remove) setQuery('')
      requestAnimationFrame(() => inputRef.current?.focus({ preventScroll: true }))
    })
  }

  return (
    <section className="task-links" aria-labelledby={heading}>
      <h3 id={heading}>{t('links.heading')}</h3>
      <dl>
        {(Object.keys(groups) as Group[]).map((relation) => {
          const ids = [...new Set(task[relation])]
          if (relation === 'previous_steps' && !ids.length) return null
          return (
            <div className="task-link-group" key={relation}>
              <dt>{groups[relation]}</dt>
              <dd>
                {!ids.length && <span className="task-links-empty">{t('links.none')}</span>}
                {ids.length > 0 && <ul>
                  {ids.map((id) => {
                    const target = byId.get(id)
                    return <li key={id}>
                      {target
                        ? <button className="task-link-target" type="button" onClick={() => navigate(target)}>
                          <code>{id}</code> {target.title}
                        </button>
                        : <span>{t('links.unknown', { id })}</span>}
                      {!locked && <button className="icon-button" type="button" title={t('links.remove', { id, relation: groups[relation] })}
                        aria-label={t('links.remove', { id, relation: groups[relation] })} onClick={() => change(relation, id, true)}>
                        <CloseIcon />
                      </button>}
                    </li>
                  })}
                </ul>}
              </dd>
            </div>
          )
        })}
      </dl>
      {!locked && <form className="task-link-form" onSubmit={(event) => {
        event.preventDefault()
        if (exact) change(group, exact.id, false)
      }}>
        <select aria-label={t('links.relationship')} value={group} onChange={(event) => setGroup(event.target.value as Group)}>
          <option value="blocked_by">{groups.blocked_by}</option>
          <option value="blocks">{groups.blocks}</option>
          <option value="next_steps">{groups.next_steps}</option>
        </select>
        <input type="search" ref={inputRef} value={query} aria-label={t('links.search')}
          placeholder={t('links.search')} onChange={(event) => setQuery(event.target.value)} />
        <button type="submit" disabled={!exact}>{t('links.add')}</button>
        {search && !matches.length && <small role="status">{t('links.noMatches')}</small>}
        {matches.length > 0 && <ul className="task-link-results" aria-label={t('links.matches')}>
          {matches.slice(0, 8).map(({ id, title }) => <li key={id}>
            <button type="button" onClick={() => change(group, id, false)}><code>{id}</code> {title}</button>
          </li>)}
        </ul>}
      </form>}
      {feedback}
    </section>
  )
}
