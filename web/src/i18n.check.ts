/// <reference types="node" />

import assert from 'node:assert/strict'
import { readdirSync, readFileSync } from 'node:fs'
import { join, relative } from 'node:path'
import { fileURLToPath } from 'node:url'
import { parseSync, Visitor } from 'vite'
import type { ESTree } from 'vite'
import { en } from './i18n/en.ts'
import { t } from './i18n/index.ts'

const textAttributes = new Set(['aria-label', 'title', 'placeholder'])
const allowedText = new Set(['Tasklode', '⋯', '#', '·'])

// shortcut: inspect literal text and conditional branches, follow assignments if UI copy moves into indirect bindings.
function literalText(node: ESTree.Node): string[] {
  switch (node.type) {
    case 'Literal': return typeof node.value === 'string' ? [node.value] : []
    case 'TemplateLiteral': return node.quasis.map(({ value }) => value.cooked ?? value.raw)
    case 'ConditionalExpression': return [...literalText(node.consequent), ...literalText(node.alternate)]
    case 'BinaryExpression': return node.operator === '+' ? [...literalText(node.left), ...literalText(node.right)] : []
    case 'LogicalExpression': return node.operator === '&&'
      ? literalText(node.right)
      : [...literalText(node.left), ...literalText(node.right)]
    case 'JSXExpressionContainer': return literalText(node.expression)
    default: return []
  }
}

function inspect(file: string, source: string) {
  const { program, errors } = parseSync(file, source)
  if (errors.length) throw new Error(`${file}: ${errors[0].message}`)
  const violations: string[] = []
  const usedKeys = new Set<string>()

  function checkText(text: string, start: number) {
    if (!/\p{L}/u.test(text) || allowedText.has(text.trim())) return
    const line = source.slice(0, start).split('\n').length
    violations.push(`${file}:${line}: use t() for ${JSON.stringify(text.trim())}`)
  }

  function checkChildren({ children }: ESTree.JSXElement | ESTree.JSXFragment) {
    for (const child of children) {
      if (child.type !== 'JSXExpressionContainer') continue
      for (const text of literalText(child)) checkText(text, child.start)
    }
  }

  new Visitor({
    JSXText: (node) => checkText(node.value, node.start),
    JSXElement: checkChildren,
    JSXFragment: checkChildren,
    JSXAttribute(node) {
      if (node.name.type !== 'JSXIdentifier' || !textAttributes.has(node.name.name) || !node.value) return
      for (const text of literalText(node.value)) checkText(text, node.value.start)
    },
    CallExpression(node) {
      if (node.callee.type !== 'Identifier' || node.callee.name !== 't' || !node.arguments[0]) return
      for (const key of literalText(node.arguments[0])) usedKeys.add(key)
    },
  }).visit(program)
  return { violations, usedKeys }
}

assert.equal(t('card.menu.edit'), 'Edit')
assert.equal(t('app.projectTitle', { project: 'Ogród {project}' }), 'Ogród {project} — Tasklode')
assert.equal(t('archive.confirm.one', { count: 1, name: 'Inbox {count}' }), 'Archive 1 task in Inbox {count}?')
assert.equal(t('archive.confirm.other', { count: 0, name: 'Inbox' }), 'Archive 0 tasks in Inbox?')

const fixture = inspect('fixture.tsx', `
  const unrelated = 'unused.key'
  const example = <>
    <h1>Tasklode</h1>
    <button aria-label="Inline label" title={active ? translated : 'Inline title'}>Inline text</button>
    <input placeholder={\`Search \${field}\`} />
    <span title={'Inline ' + 'tooltip'}>{'Inline expression'}</span>
    <button aria-label={t(active ? 'first.key' : 'second.key')}>⋯</button>
  </>
`)
assert.equal(fixture.violations.length, 7)
assert.deepEqual([...fixture.usedKeys], ['first.key', 'second.key'])

const src = fileURLToPath(new URL('./', import.meta.url))
const usedKeys = new Set<string>()
const violations: string[] = []
let tsxFiles = 0

for (const entry of readdirSync(src, { recursive: true, withFileTypes: true })) {
  if (!entry.isFile() || !/\.tsx?$/.test(entry.name) || entry.name.endsWith('.check.ts')) continue
  const path = join(entry.parentPath, entry.name)
  const file = relative(src, path)
  if (file === join('i18n', 'en.ts')) continue
  const result = inspect(file, readFileSync(path, 'utf8'))
  if (file.endsWith('.tsx')) {
    tsxFiles++
    violations.push(...result.violations)
  }
  for (const key of result.usedKeys) usedKeys.add(key)
}

const keys = Object.keys(en)
for (const key of keys) {
  if (!usedKeys.has(key)) violations.push(`i18n/en.ts: unused key ${key}`)
}
assert.equal(violations.length, 0, violations.join('\n'))
console.log(`i18n: ${tsxFiles} TSX files and ${keys.length} message keys checked`)
