import { taskCommitMessage } from './gitStatus.ts'

const paths = [
  '.tasklode/boards/main/TL-7-sunrise.md',
  '.tasklode/boards/main/TL-3-west.md',
  '.tasklode/boards/other/TL-7-east.md',
  '.tasklode/boards/other/TL-10-north.md',
  '.tasklode/config.yml',
]
if (taskCommitMessage(paths, 'TL') !== 'Update tasks: TL-3, TL-7, TL-10') throw new Error('Expected sorted unique task IDs')
if (taskCommitMessage(['.tasklode/users.yml'], 'TL') !== 'Update tasks') throw new Error('Expected the settings-only message')
if (taskCommitMessage([...paths, '.tasklode/boards/main/TEAM-2-3-sunrise.md'], 'TEAM-2') !== 'Update tasks: TEAM-2-3') {
  throw new Error('Expected the full configured prefix before the task number')
}
console.log('3 Git message checks passed')
