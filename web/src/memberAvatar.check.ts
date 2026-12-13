import assert from 'node:assert/strict'
import { avatarPresentation } from './memberAvatar.ts'
import type { BoardUser } from './api.ts'

const member: BoardUser = { id: '@jo-ng', kind: 'human', name: 'Jo Ng', github: 'jo-ng', gitlab: 'jo.ng' }
const src = 'https://github.com/jo-ng.png?size=40'

assert.equal(avatarPresentation(member, false), null)
assert.equal(avatarPresentation({ ...member, github: null, gitlab: null }, true), null)
assert.deepEqual(avatarPresentation(member, true), { initials: 'JN', src })
assert.deepEqual(avatarPresentation(member, true, src), { initials: 'JN', src: undefined })
assert.deepEqual(avatarPresentation({ ...member, name: null, github: null }, true), { initials: 'JN', src: undefined })
assert.equal(avatarPresentation({ ...member, github: 'new-login' }, true, src)?.src, 'https://github.com/new-login.png?size=40')
