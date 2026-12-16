/// <reference types="node" />

import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'

const css = readFileSync(new URL('index.css', import.meta.url), 'utf8').replace(/\/\*[\s\S]*?\*\//g, '')
const rules = [...css.matchAll(/([^{}]+)\{([^{}]*)\}/g)]
const hiddenOutlineSelectors = new Set(
  rules
    .filter(([, , declarations]) => /(?:^|;)\s*outline:\s*none\s*(?:;|$)/.test(declarations))
    .flatMap(([, selector]) => selector.split(',').map((part) => part.trim())),
)

assert.ok(hiddenOutlineSelectors.has(':focus:not(:focus-visible)'))
assert.ok(hiddenOutlineSelectors.has(':root[data-pointer-focus] :focus'))
assert.ok(rules.some(([, selector, declarations]) =>
  selector.trim() === ':focus-visible' && /outline:\s*2px solid/.test(declarations),
))
console.log('Global focus outline rules checked')
