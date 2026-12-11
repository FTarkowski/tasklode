import { taskCommitMessage } from './gitStatus.ts'

const paths = [
  '.tasklode/boards/main/TL-7-sunrise.md',
  '.tasklode/boards/main/TL-3-west.md',
  '.tasklode/boards/other/TL-7-east.md',
  '.tasklode/boards/other/TL-10-north.md',
  '.tasklode/config.yml',
]
if (taskCommitMessage(paths) !== 'Update tasks: TL-3, TL-7, TL-10') throw new Error('Expected sorted unique task IDs')
if (taskCommitMessage(['.tasklode/users.yml']) !== 'Update tasks') throw new Error('Expected the settings-only message')
console.log('2 Git message checks passed')
