try {
  const theme = localStorage.getItem('tasklode-theme-cache') ?? localStorage.getItem('tasklode-theme')
  const mode = localStorage.getItem('tasklode-mode-cache') ?? localStorage.getItem('tasklode-mode')
  const style = localStorage.getItem('tasklode-style-cache') ?? localStorage.getItem('tasklode-style')
  if (theme === 'github') document.documentElement.dataset.theme = theme
  if (style === 'elevated') document.documentElement.dataset.style = style
  if (mode === 'dark' || mode === 'light') document.documentElement.dataset.mode = mode
} catch {
  // Storage may be unavailable.
}
