try {
  const theme = localStorage.getItem('tasklode-theme-cache') ?? localStorage.getItem('tasklode-theme')
  const mode = localStorage.getItem('tasklode-mode-cache') ?? localStorage.getItem('tasklode-mode')
  if (theme === 'github') document.documentElement.dataset.theme = theme
  if (mode === 'dark' || mode === 'light') document.documentElement.dataset.mode = mode
} catch {
  // Storage may be unavailable.
}
