import { deferReload, retryDelay } from './liveReload.ts'

function equal(actual: number | boolean, expected: number | boolean) {
  if (actual !== expected) throw new Error(`Expected ${expected}, got ${actual}.`)
}

for (const [failures, delay] of [[0, 2000], [1, 5000], [2, 10_000], [3, 10_000]]) {
  equal(retryDelay(failures), delay)
}
equal(deferReload(false, 0), false)
equal(deferReload(true, 0), true)
equal(deferReload(false, 1), true)
equal(deferReload(false, 0, true), true)
console.log('Live reload checks passed (8 assertions).')
