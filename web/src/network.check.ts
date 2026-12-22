/// <reference types="node" />

import assert from 'node:assert/strict'
import { readdirSync, readFileSync } from 'node:fs'
import { join, relative, sep } from 'node:path'
import { fileURLToPath } from 'node:url'

// shortcut: check literal URLs only, add a browser request test if hosts become dynamic.
const urls = (text: string) => text.match(/(?:https?:|wss?:)?\/\/(?!\/)[^\s"'`<>]+/gi) ?? []
assert.deepEqual(urls('fetch("/api/boards"); url("//cdn.test/font"); <img src="https://img.test/a">'),
  ['//cdn.test/font', 'https://img.test/a'])

const web = fileURLToPath(new URL('../', import.meta.url))
const files = ['index.html']
for (const dir of ['src', 'public']) {
  for (const entry of readdirSync(join(web, dir), { recursive: true, withFileTypes: true })) {
    if (!entry.isFile() || entry.name.endsWith('.check.ts')) continue
    const file = relative(web, join(entry.parentPath, entry.name))
    if (/\.(?:[cm]?[jt]sx?|css|html|svg)$/i.test(file)) files.push(file.split(sep).join('/'))
  }
}

const found = files.flatMap(file => urls(readFileSync(join(web, file), 'utf8')).map(url => `${file} ${url}`))
assert.deepEqual(found.sort(), [
  'public/favicon.svg http://www.w3.org/2000/svg',
  'src/App.tsx https://github.com/FTarkowski/tasklode#install',
  'src/PeopleManager.tsx https://github.com/${encodeURIComponent(member.github)}',
  'src/PeopleManager.tsx https://gitlab.com/${encodeURIComponent(member.gitlab)}',
  'src/SettingsWindow.tsx https://github.com/FTarkowski/tasklode/blob/main/docs/agents.md',
  'src/SettingsWindow.tsx https://github.com/FTarkowski/tasklode/blob/main/docs/cli.md',
  'src/demo/backend.ts https://tasklode.invalid',
  'src/memberAvatar.ts https://github.com/${encodeURIComponent(member.github)}.png?size=40',
])
console.log(`network: checked literal URLs in ${files.length} files`)
