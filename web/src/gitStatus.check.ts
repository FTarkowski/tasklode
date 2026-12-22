import { gitCommitUnavailable, gitStatusPreview, taskCommitMessage } from './gitStatus.ts'
import type { GitStatus } from './api.ts'

const paths = [
  '.tasklode/boards/main/TL-7-sunrise.md',
  '.tasklode/boards/main/TL-3-west.md',
  '.tasklode/boards/other/TL-7-east.md',
  'docs/todo/TL-10-north.md',
  '.tasklode/config.yml',
]
if (taskCommitMessage(paths, 'TL') !== 'Update tasks: TL-3, TL-7, TL-10') throw new Error('Expected sorted unique task IDs')
if (taskCommitMessage(['.tasklode/users.yml'], 'TL') !== 'Update board files') throw new Error('Expected the settings-only message')
if (taskCommitMessage([...paths, '.tasklode/boards/main/TEAM-2-3-sunrise.md'], 'TEAM-2') !== 'Update tasks: TEAM-2-3') {
  throw new Error('Expected the full configured prefix before the task number')
}
if (taskCommitMessage([...paths, '.tasklode/boards/main/OPS-20-new.md'], 'OPS') !== 'Update tasks: OPS-20, TL-3, TL-7, TL-10') {
  throw new Error('Expected old and new task IDs after changing the prefix')
}
const adopted = 'docs/todo/old-note.md'
if (taskCommitMessage([adopted, paths[0]], 'TL', { [adopted]: 'TL-8', [paths[0]]: 'TL-9' }) !== 'Update tasks: TL-8, TL-9') {
  throw new Error('Expected frontmatter IDs to take precedence over names')
}
const status: GitStatus = {
  branch: 'main', ahead: 2, behind: 1, dirty: paths, repository_wide: false, id_prefix: 'TL', task_ids: {}, last_commit: null,
}
const preview = gitStatusPreview(status)
if (!preview.summary.includes('main · 2 ahead · 1 behind · 5 changed board files')
  || preview.paths.join() !== paths.slice(0, 3).join() || preview.remaining !== 2) {
  throw new Error('Expected the branch, divergence, total, and first three changed paths')
}
if (!gitStatusPreview({ ...status, dirty: [adopted] }).summary.endsWith('1 changed board file')) {
  throw new Error('Expected singular changed file count')
}
if (gitCommitUnavailable(status, '', false, false) !== ''
  || gitCommitUnavailable({ ...status, dirty: [] }, '', false, false) !== 'No board or Tasklode changes.'
  || gitCommitUnavailable(undefined, 'No Git repository.', false, false) !== 'No Git repository.'
  || !gitCommitUnavailable(status, '', true, false)
  || gitCommitUnavailable(status, '', false, true) !== 'Server offline.') {
  throw new Error('Expected Commit availability and explanations')
}
console.log('8 Git status and message checks passed')
