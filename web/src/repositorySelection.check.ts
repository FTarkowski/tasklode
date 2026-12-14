import assert from 'node:assert/strict'
import { selectRepository } from './repositorySelection.ts'

const repos = [{ slug: 'garden', name: 'Garden' }, { slug: 'studio', name: 'Studio' }]
assert.equal(selectRepository(repos, null, null), repos[0])
assert.equal(selectRepository(repos, null, 'studio'), repos[1])
assert.equal(selectRepository(repos, 'garden', 'studio'), repos[0])
assert.equal(selectRepository(repos, null, 'removed'), repos[0])
assert.equal(selectRepository(repos, 'removed', 'studio'), undefined)
assert.equal(selectRepository([], null, 'studio'), undefined)
console.log('repository selection: 6 checks passed')
