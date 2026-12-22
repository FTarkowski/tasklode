import { StrictMode } from 'react'
import { createRoot } from 'react-dom/client'
import './index.css'
import App from './App.tsx'
// After App so it overrides component styles of the same weight.
import './elevated.css'
import { getRepositories, setRepository } from './api.ts'
import { readLocal, saveLocal } from './preferences.ts'
import { repositoryKey, selectRepository } from './repositorySelection.ts'
import { t } from './i18n/index.ts'

const documentRoot = document.documentElement
// Browsers can match :focus-visible on text fields even after a pointer press.
window.addEventListener('pointerdown', () => documentRoot.setAttribute('data-pointer-focus', ''), { capture: true })
// Only navigation keys switch to keyboard focus rings; Super, Shift or shortcuts must not.
const navigationKeys = new Set(['Tab', 'ArrowUp', 'ArrowDown', 'ArrowLeft', 'ArrowRight', 'Home', 'End', 'PageUp', 'PageDown'])
window.addEventListener('keydown', (event) => {
  if (navigationKeys.has(event.key) && !event.altKey && !event.ctrlKey && !event.metaKey) {
    documentRoot.removeAttribute('data-pointer-focus')
  }
}, { capture: true })

const root = createRoot(document.getElementById('root')!)

// The browser can restore this tab before the service has started or loaded its repository
// list, so a missing repository or a failed load is retried for about a minute first.
const retryDelays = [1, 2, 3, 5, 8, 13, 21].map((seconds) => seconds * 1000)
let attempt = 0

function retryLater(): boolean {
  const delay = retryDelays[attempt++]
  if (delay === undefined) return false
  window.setTimeout(() => void run(), delay)
  return true
}

function run() {
  return start().catch((error: unknown) => {
    const message = error instanceof Error ? error.message : t('app.unexpectedError')
    const retrying = retryLater()
    root.render(<div className="notice error" role="alert">
      <p>{t('app.loadRepositoriesError', { error: message })}</p>
      {retrying && <p role="status">{t('app.retrying')}</p>}
    </div>)
  })
}

async function start() {
  const catalog = await getRepositories()
  if (!catalog || (catalog.pinned && catalog.repos.length === 0)) {
    root.render(<StrictMode><App /></StrictMode>)
    return
  }
  if (catalog.repos.length === 0) {
    root.render(<p className="notice" role="status">{t('app.noRepositories')}</p>)
    return
  }
  const url = new URL(location.href)
  const explicit = catalog.pinned ?? url.searchParams.get('repo')
  const repo = selectRepository(catalog.repos, explicit, readLocal(repositoryKey))
  if (!repo || repo.warning) {
    const retrying = !repo && explicit !== null && retryLater()
    const unavailable = repo ? [repo] : catalog.repos.filter(({ warning }) => warning)
    const hub = catalog.pinned
      ? location.origin.replace(location.hostname, 'tasklode.localhost')
      : '/'
    root.render(<div className="notice error" role="alert">
      {unavailable.length ? <>
        {unavailable.map(({ slug, name, path, warning }) =>
          <p key={slug}>{t('app.repositoryUnavailable', { name: path ?? name, warning: warning ?? '' })}</p>
        )}
        <p>{t('app.removeRepositoryHint')}</p>
      </> : <p>{t('app.repositoryMissing')}</p>}
      {retrying && <p role="status">{t('app.retrying')}</p>}
      {(catalog.pinned || explicit !== null) && <a href={hub}>{t('app.openRepositories')}</a>}
    </div>)
    return
  }
  url.searchParams.set('repo', repo.slug)
  history.replaceState(history.state, '', url)
  saveLocal(repositoryKey, repo.slug)
  setRepository(repo.slug)
  root.render(<StrictMode><App repositories={catalog.repos} repository={repo.slug} /></StrictMode>)
}

void run()
