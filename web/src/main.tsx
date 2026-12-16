import { StrictMode } from 'react'
import { createRoot } from 'react-dom/client'
import './index.css'
import App from './App.tsx'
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

async function start() {
  const catalog = await getRepositories()
  if (!catalog || catalog.pinned) {
    root.render(<StrictMode><App /></StrictMode>)
    return
  }
  if (catalog.repos.length === 0) {
    root.render(<p className="notice" role="status">{t('app.noRepositories')}</p>)
    return
  }
  const url = new URL(location.href)
  const repo = selectRepository(catalog.repos, url.searchParams.get('repo'), readLocal(repositoryKey))
  if (!repo) {
    root.render(<p className="notice error" role="alert">
      {t('app.repositoryMissing')} <a href="/">{t('app.openRepositories')}</a>
    </p>)
    return
  }
  url.searchParams.set('repo', repo.slug)
  history.replaceState(history.state, '', url)
  saveLocal(repositoryKey, repo.slug)
  setRepository(repo.slug)
  root.render(<StrictMode><App repositories={catalog.repos} repository={repo.slug} /></StrictMode>)
}

void start().catch((error: unknown) => {
  const message = error instanceof Error ? error.message : t('app.unexpectedError')
  root.render(<p className="notice error" role="alert">{t('app.loadRepositoriesError', { error: message })}</p>)
})
