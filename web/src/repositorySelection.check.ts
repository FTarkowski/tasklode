import assert from 'node:assert/strict'
import { selectRepository, updateRepositoryLabel } from './repositorySelection.ts'

const repos = [{ slug: 'garden', name: 'Garden' }, { slug: 'studio', name: 'Studio' }]
assert.equal(selectRepository(repos, null, null), repos[0])
assert.equal(selectRepository(repos, null, 'studio'), repos[1])
assert.equal(selectRepository(repos, 'garden', 'studio'), repos[0])
assert.equal(selectRepository(repos, null, 'removed'), repos[0])
assert.equal(selectRepository(repos, 'removed', 'studio'), undefined)
assert.equal(selectRepository([], null, 'studio'), undefined)
const unavailable = { ...repos[0], warning: 'Missing config' }
assert.equal(selectRepository([unavailable, repos[1]], null, 'garden'), repos[1])
assert.equal(selectRepository([unavailable, repos[1]], 'garden', 'studio'), unavailable)
assert.equal(selectRepository([unavailable], null, null), undefined)
// The same explicit URL works again after a refreshed catalog reports the restored repository.
assert.equal(selectRepository(repos, unavailable.slug, null), repos[0])
const repositories = [{ slug: 'garden', name: 'Garden' }, { slug: 'notes', name: 'Notes' }]
const renamed = updateRepositoryLabel(repositories, 'garden', 'New Garden')
assert.deepEqual(renamed, [{ slug: 'garden', name: 'New Garden' }, repositories[1]])
assert.equal(repositories[0].name, 'Garden')
assert.equal(updateRepositoryLabel(renamed, 'garden', 'garden')[0].name, 'garden')

console.log('repository selection: 13 checks passed')
