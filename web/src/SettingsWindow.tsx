import { useEffect, useId, useLayoutEffect, useRef, useState } from 'react'
import type { ReactNode } from 'react'
import Field from './Field.tsx'
import { changePerson, getAbout } from './api.ts'
import type { BoardSummary, BoardUser, Preferences } from './api.ts'
import type { usePreferences } from './preferences.ts'
import { parseDateFormat } from './cardDisplay.ts'
import { CloseIcon } from './icons.tsx'
import { MemberForm } from './PeopleManager.tsx'
import SettingsForm from './SettingsForm.tsx'
import { sections } from './settingsNavigation.ts'
import type { SettingsSection } from './settingsNavigation.ts'
import { keepFocus, useBackdropDismiss } from './useBackdropDismiss.ts'
import { t } from './i18n/index.ts'
import './settings.css'

function sectionLabel(section: SettingsSection) {
  switch (section) {
    case 'profile': return t('settings.profile')
    case 'appearance': return t('settings.appearance')
    case 'members': return t('settings.members')
    case 'board': return t('view.board')
    case 'git': return t('git.label')
    case 'about': return t('settings.about')
  }
}

export default function SettingsWindow({ section, closing, onSection, onClose, onClosed, reduceMotion, children }: {
  section: SettingsSection
  closing: boolean
  onSection: (section: SettingsSection) => void
  onClose: () => void
  onClosed: () => void
  reduceMotion: boolean
  children: ReactNode
}) {
  const dialogRef = useRef<HTMLDialogElement>(null)
  const contentRef = useRef<HTMLDivElement>(null)
  const closed = useRef(onClosed)
  const heading = useId()
  const sectionHeading = useId()
  const backdrop = useBackdropDismiss(onClose)

  useLayoutEffect(() => { closed.current = onClosed }, [onClosed])

  useLayoutEffect(() => {
    const dialog = dialogRef.current
    if (dialog && !dialog.open) {
      dialog.showModal()
      dialog.querySelector<HTMLButtonElement>('[aria-current="page"]')?.focus({ preventScroll: true })
    }
    contentRef.current?.scrollTo(0, 0)
  }, [section])

  useLayoutEffect(() => {
    const dialog = dialogRef.current
    if (!closing || !dialog?.open) return
    const finish = () => {
      dialog.close()
      closed.current()
    }
    if (reduceMotion || matchMedia('(prefers-reduced-motion: reduce)').matches) {
      finish()
      return
    }
    const timer = window.setTimeout(finish, 200)
    return () => window.clearTimeout(timer)
  }, [closing, reduceMotion])

  return (
    <dialog ref={dialogRef} className="settings-window" data-closing={closing || undefined}
      aria-labelledby={heading} {...backdrop} onKeyDown={(event) => {
        if (event.target instanceof Element && event.target.closest('dialog') === event.currentTarget) keepFocus(event)
      }} onCancel={(event) => {
        event.preventDefault()
        event.stopPropagation()
        onClose()
      }}>
      <header className="settings-header">
        <h2 id={heading}>{t('settings.title')}</h2>
        <button type="button" className="icon-button" aria-label={t('common.close')} title={t('common.close')} onClick={onClose}>
          <CloseIcon />
        </button>
      </header>
      <div className="settings-layout">
        <nav className="settings-nav" aria-label={t('settings.sections')}>
          {sections.map((key) => (
            <button type="button" key={key} aria-current={key === section ? 'page' : undefined}
              onClick={() => onSection(key)}>{sectionLabel(key)}</button>
          ))}
        </nav>
        <section className="settings-content" ref={contentRef} aria-labelledby={sectionHeading}>
          <h2 id={sectionHeading}>{sectionLabel(section)}</h2>
          {children}
        </section>
      </div>
    </dialog>
  )
}

export function AppearanceSettings({ prefs, disabled, onChange }: {
  prefs: Preferences
  disabled: boolean
  onChange: (patch: Preferences) => void
}) {
  return (
    <fieldset className="settings-appearance" disabled={disabled}>
      <Field className="settings-option" label={t('theme.label')}>
        {(controlId) => <select id={controlId} value={prefs.theme ?? 'tasklode'} onChange={(event) => onChange({ theme: event.target.value === 'github' ? 'github' : 'tasklode' })}>
          <option value="tasklode">{t('theme.tasklode')}</option>
          <option value="github">{t('theme.github')}</option>
        </select>}
      </Field>
      <Field className="settings-option" label={t('theme.style')}>
        {(controlId) => <select id={controlId} value={prefs.style ?? 'outlined'} onChange={(event) => onChange({ style: event.target.value === 'elevated' ? 'elevated' : 'outlined' })}>
          <option value="outlined">{t('theme.outlined')}</option>
          <option value="elevated">{t('theme.elevated')}</option>
        </select>}
      </Field>
      <Field className="settings-option" label={t('theme.colorMode')}>
        {(controlId) => <select id={controlId} value={prefs.mode ?? 'system'} onChange={(event) => {
          const value = event.target.value
          onChange({ mode: value === 'dark' || value === 'light' ? value : 'system' })
        }}>
          <option value="system">{t('theme.system')}</option>
          <option value="dark">{t('theme.dark')}</option>
          <option value="light">{t('theme.light')}</option>
        </select>}
      </Field>
      <Field className="settings-option" label={t('settings.dateFormat')}>
        {(controlId) => <select id={controlId} value={prefs.date_format ?? 'short'} onChange={(event) =>
          onChange({ date_format: parseDateFormat(event.target.value) ?? 'short' })}>
          <option value="short">{t('settings.dateFormatShort')}</option>
          <option value="dmy">{t('settings.dateFormatDayMonth')}</option>
          <option value="mdy">{t('settings.dateFormatMonthDay')}</option>
        </select>}
      </Field>
      <Field className="settings-option" label={t('settings.language')}>
        {(controlId) => <select id={controlId} value={prefs.language ?? 'en'} onChange={() => onChange({ language: 'en' })}>
          <option value="en">{t('settings.english')}</option>
        </select>}
      </Field>
      <Field className="settings-option" label={<>{t('settings.reduceMotion')}<small>{t('settings.reduceMotionHelp')}</small></>}>
        {(controlId) => <input id={controlId} type="checkbox" checked={prefs.reduce_motion === true}
          onChange={(event) => onChange({ reduce_motion: event.target.checked })} />}
      </Field>
      <Field className="settings-option" label={t('settings.cardOpen')}>
        {(controlId) => <select id={controlId} value={prefs.card_open ?? 'double_click'} onChange={(event) => {
          onChange({ card_open: event.target.value === 'single_click' ? 'single_click' : 'double_click' })
        }}>
          <option value="double_click">{t('settings.cardOpenDoubleClick')}</option>
          <option value="single_click">{t('settings.cardOpenSingleClick')}</option>
        </select>}
      </Field>
      <Field className="settings-option" label={<>{t('settings.showAvatars')}<small>{t('settings.showAvatarsHelp')}</small></>}>
        {(controlId) => <input id={controlId} type="checkbox" checked={prefs.show_avatars === true}
          onChange={(event) => onChange({ show_avatars: event.target.checked })} />}
      </Field>
      <Field className="settings-option" label={<>{t('settings.shortcuts')}<small>{t('settings.shortcutsHelp')}</small></>}>
        {(controlId) => <input id={controlId} type="checkbox" checked={prefs.shortcuts_enabled !== false}
          onChange={(event) => onChange({ shortcuts_enabled: event.target.checked })} />}
      </Field>
      <Field className="settings-option" label={t('settings.showLinkArrows')}>
        {(controlId) => <input id={controlId} type="checkbox" checked={prefs.show_link_arrows !== false}
          onChange={(event) => onChange({ show_link_arrows: event.target.checked })} />}
      </Field>
      <Field className="settings-option" label={t('settings.linkArrowSeconds')}>
        {(controlId) => <select id={controlId} value={prefs.link_arrow_seconds ?? 5} disabled={prefs.show_link_arrows === false}
          onChange={(event) => onChange({ link_arrow_seconds: Number(event.target.value) })}>
          {Array.from({ length: 30 }, (_, index) => index + 1).map((value) =>
            <option key={value} value={value}>{t('settings.seconds', { value })}</option>)}
        </select>}
      </Field>
      <Field className="settings-option" label={<>{t('settings.activityDisplay')}<small>{t('settings.activityDisplayHelp')}</small></>}>
        {(controlId) => <select id={controlId} value={prefs.activity_display ?? 'highlight_and_label'} onChange={(event) => {
          const value = event.target.value
          onChange({ activity_display: value === 'label' || value === 'off' ? value : 'highlight_and_label' })
        }}>
          <option value="highlight_and_label">{t('settings.activityHighlightAndLabel')}</option>
          <option value="label">{t('settings.activityLabelOnly')}</option>
          <option value="off">{t('settings.activityOff')}</option>
        </select>}
      </Field>
    </fieldset>
  )
}

export function ProfileSettings({ profile, users, boards, disabled, preferencesDisabled, onSaved }: {
  profile: ReturnType<typeof usePreferences>
  users: BoardUser[]
  boards: BoardSummary[]
  disabled: boolean
  preferencesDisabled: boolean
  onSaved: () => void
}) {
  const [action, setAction] = useState<'add' | 'email'>()
  const emailPrivacy = useId()
  const user = users.find(({ id }) => id === profile.identity?.user)
  const source = profile.identity?.source
  const homeBoard = profile.prefs.home_board ?? ''
  const missingHomeBoard = homeBoard !== '' && !boards.some(({ id }) => id === homeBoard)
  return (
    <>
      {profile.identity ? <dl className="settings-facts">
        <dt>{t('settings.currentMember')}</dt>
        <dd>{user?.name ? t('people.nameWithId', { name: user.name, id: user.id }) : profile.identity.user ?? t('settings.noMember')}</dd>
        <dt>{t('settings.detectedBy')}</dt>
        <dd>{t(source === 'git' ? 'settings.detectedGit' : source === 'browser' ? 'settings.detectedBrowser' : 'common.none')}</dd>
      </dl> : <p role="status">{t('settings.detecting')}</p>}
      <Field className="editor-field settings-profile-pick" label={t('settings.browserMember')}>
        {(controlId) => <select id={controlId} value={profile.browser ?? ''} disabled={users.length === 0} onChange={(event) => profile.chooseBrowser(event.target.value || null)}>
          <option value="">{t('common.none')}</option>
          {users.map(({ id, name }) => <option key={id} value={id}>{name ? t('people.nameWithId', { name, id }) : id}</option>)}
        </select>}
      </Field>
      <p className="settings-meta">{t('settings.browserHelp')}</p>
      <div className="settings-tools">
        <button type="button" disabled={disabled || !user} onClick={() => setAction('email')}>{t('settings.setEmail')}</button>
        <button type="button" disabled={disabled} onClick={() => setAction('add')}>{t('settings.addYourself')}</button>
      </div>
      <Field className="editor-field settings-profile-pick" label={t('settings.homeBoard')}>
        {(controlId) => <select id={controlId} value={homeBoard} disabled={preferencesDisabled || (boards.length === 0 && !missingHomeBoard)}
          onChange={(event) => profile.change({ home_board: event.target.value || null })}>
          <option value="">{t('settings.firstBoard')}</option>
          {missingHomeBoard && <option value={homeBoard} disabled>{t('settings.unavailableHomeBoard', { id: homeBoard })}</option>}
          {boards.map(({ id }) => <option key={id} value={id}>{id}</option>)}
        </select>}
      </Field>
      {action === 'add' && <MemberForm disabled={disabled} onClose={() => setAction(undefined)}
        onSaved={(id) => {
          profile.chooseBrowser(id)
          onSaved()
        }} />}
      {action === 'email' && user && <SettingsForm key={user.id} title={t('settings.setEmail')} disabled={disabled}
        description={t('settings.emailHelp')} onClose={() => setAction(undefined)} onSubmit={async (data) => {
          await changePerson(user.id, { email: String(data.get('email')).trim() || null })
          profile.chooseBrowser(user.id)
          onSaved()
        }}>
        <Field label={t('people.emailOptional')}>
          {(controlId) => <input id={controlId} name="email" type="email" maxLength={254} defaultValue={user.email ?? ''} aria-describedby={emailPrivacy} />}
        </Field>
        <p className="settings-meta" id={emailPrivacy}>{t('people.emailPrivacy')}</p>
      </SettingsForm>}
    </>
  )
}

export function AboutSettings() {
  const [about, setAbout] = useState<Awaited<ReturnType<typeof getAbout>>>()
  const [error, setError] = useState('')
  useEffect(() => {
    const controller = new AbortController()
    getAbout(controller.signal).then((data) => {
      if (!controller.signal.aborted) setAbout(data)
    }, (failure: unknown) => {
      if (!controller.signal.aborted) setError(failure instanceof Error ? failure.message : t('request.incomplete'))
    })
    return () => controller.abort()
  }, [])
  return (
    <>
      {error && <p className="editor-error" role="alert">{error}</p>}
      {!about && !error && <p role="status">{t('settings.loadingAbout')}</p>}
      {about && <dl className="settings-facts">
        <dt>{t('settings.version')}</dt><dd>{about.version}</dd>
        <dt>{t('settings.repositoryPath')}</dt><dd><code>{about.path}</code></dd>
        <dt>{t('settings.access')}</dt><dd>{t(about.read_only ? 'lock.readOnly' : 'settings.readWrite')}</dd>
      </dl>}
      <ul className="settings-doc-links">
        <li><a href="https://github.com/FTarkowski/tasklode/blob/main/docs/cli.md" target="_blank" rel="noreferrer">{t('settings.cliDocs')}</a></li>
        <li><a href="https://github.com/FTarkowski/tasklode/blob/main/docs/agents.md" target="_blank" rel="noreferrer">{t('settings.agentDocs')}</a></li>
      </ul>
    </>
  )
}
