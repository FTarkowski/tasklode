/// <reference types="node" />

import { readdirSync, readFileSync } from 'node:fs'

const src = new URL('./', import.meta.url)
const css = readFileSync(new URL('index.css', src), 'utf8').replace(/\/\*[\s\S]*?\*\//g, '')
const selectors = new Set(
  [...css.matchAll(/([^{}]+)\{([^{}]*)\}/g)]
    .filter(([, , declarations]) => /(?:^|;)\s*outline:\s*none\s*(?:;|$)/.test(declarations))
    .flatMap(([, selector]) => selector.split(',').map((part) => part.trim())),
)

let count = 0
for (const name of readdirSync(src).filter((file) => file.endsWith('.tsx'))) {
  const source = readFileSync(new URL(name, src), 'utf8')
  // shortcut: direct JSX attributes in source files; use a JSX parser if these move into spreads or expressions.
  for (const tag of source.split(/(?=<\/?[a-zA-Z][\w.-]*(?:\s|\/?>))/)) {
    const tabindex = /\stabIndex\s*=\s*\{\s*-1\s*\}/.exec(tag)
    if (!tabindex) continue
    const after = tag.slice(tabindex.index + tabindex[0].length).split(/(?<!=)>/)[0]
    const attributes = tag.slice(0, tabindex.index) + after
    // Menu items and listbox options are keyboard destinations with visible focus.
    if (/\srole=["'](?:menuitem|option)["']/.test(attributes)) continue
    const classes = /\sclassName=["']([^"']+)["']/.exec(attributes)?.[1].split(/\s+/).filter(Boolean)
    if (classes?.includes('editor-error') && /\srole=["']alert["']/.test(attributes)) continue
    if (!classes?.length) throw new Error(`${name}: tabIndex={-1} needs a className with a focus rule`)
    for (const nameOfClass of classes) {
      if (!selectors.has(`.${nameOfClass}:focus`) && !selectors.has(`.${nameOfClass}:focus:not(:focus-visible)`)) {
        throw new Error(`${name}: .${nameOfClass} must hide the outline for pointer focus`)
      }
      count++
    }
  }
}
if (!count) throw new Error('No focus rules checked')
console.log(`${count} focus rules checked`)
