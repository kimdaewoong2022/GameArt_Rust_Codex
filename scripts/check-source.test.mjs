// Exercise the actual CLI in disposable repositories. Never inherit the caller's
// GIT_INDEX_FILE, repository, hooks, credentials or network transports.
import assert from 'node:assert/strict'
import { spawnSync } from 'node:child_process'
import { copyFileSync, mkdirSync, mkdtempSync, rmSync, unlinkSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { dirname, join, resolve } from 'node:path'
import { test } from 'node:test'

const marker = 'hf_' + 'x'.repeat(32)
const script = 'scripts/check-source.mjs'
const table = 'docs/runtime.md'
const manifest = 'scripts/models.json'
const model = { filename: 'fixture', url: 'local', subdir: 'fixture', bytes: 23, sha256: 'sample' }
const row = '|`fixture/`|[fixture](local)|23|sample|'

function fixture(t) {
  const parent = resolve(tmpdir())
  const cwd = mkdtempSync(join(parent, 'gameart 공개 검사 '))
  t.after(() => {
    assert.equal(dirname(cwd), parent)
    rmSync(cwd, { recursive: true, force: true, maxRetries: 3 })
  })
  const env = {
    ...Object.fromEntries(Object.entries(process.env).filter(([key]) => !/^GIT_/i.test(key))),
    GIT_CONFIG_GLOBAL: join(cwd, '.git', 'empty-global'),
    GIT_CONFIG_NOSYSTEM: '1', GIT_ALLOW_PROTOCOL: '', GIT_TERMINAL_PROMPT: '0',
    GIT_AUTHOR_NAME: 'Fixture', GIT_COMMITTER_NAME: 'Fixture',
    GIT_AUTHOR_EMAIL: 'fixture@example.invalid', GIT_COMMITTER_EMAIL: 'fixture@example.invalid'
  }
  const run = (cmd, args) => spawnSync(cmd, args, { cwd, env, encoding: 'utf8', windowsHide: true })
  function git(...args) {
    const result = run('git', args)
    assert.equal(result.status, 0, 'Fixture git ' + args[0] + ' failed')
    return result.stdout.trim()
  }
  function write(file, text = 'harmless') {
    mkdirSync(dirname(join(cwd, file)), { recursive: true })
    writeFileSync(join(cwd, file), text)
  }
  function check(status, ...args) {
    const result = run(process.execPath, [script, ...args])
    const output = result.stdout + result.stderr
    assert.ok(!output.includes(marker), 'The scanner printed the matched value')
    assert.equal(result.status, status, output)
    return output
  }
  // Build synthetic Git objects without running commit hooks or using a real identity.
  function snapshot(message = 'fixture', ref = 'HEAD') {
    const id = git('commit-tree', git('write-tree'), '-m', message)
    git('update-ref', ref, id)
    return id
  }
  git('init', '--quiet', '--template=')
  write(manifest, JSON.stringify([model]))
  write(table, row)
  copyFileSync(new URL('./check-source.mjs', import.meta.url), join(cwd, script))
  copyFileSync(new URL('../.gitignore', import.meta.url), join(cwd, '.gitignore'))
  git('add', '--', '.gitignore', manifest, table, script)
  return { git, write, check, snapshot, remove: file => unlinkSync(join(cwd, file)) }
}

for (const file of ['generation-trials.json', 'settings.json', 'example/settings.json', 'settings-recovery-sample.json', 'input/test.png', 'output/test.png',
  'evidence/test.txt', 'staging/test.json']) {
  test('reject forced private file ' + file, t => {
    const { write, git, remove, check } = fixture(t)
    write(file)
    git('check-ignore', '--', file)
    git('add', '-f', '--', file)
    remove(file)
    assert.ok(check(1).includes('review index file · ' + file))
  })
}

test('honor new ignore rules and retain protection if an ignore rule is removed', t => {
  const { write, git, check } = fixture(t)
  write('.gitignore', '/lab-notes/\n')
  write('lab-notes/new.txt')
  write('input/old.txt')
  git('add', '-f', '--', '.gitignore', 'lab-notes/new.txt', 'input/old.txt')
  const output = check(1)
  assert.ok(output.includes('review index file · lab-notes/new.txt'))
  assert.ok(output.includes('review index file · input/old.txt'))
})

test('check staged content after local changes, deletions and size reductions', t => {
  const { write, git, remove, check } = fixture(t)
  write('changed.txt', marker)
  write('deleted.txt', marker)
  write('large.txt', 'a'.repeat(1_000_001))
  git('add', '--', 'changed.txt', 'deleted.txt', 'large.txt')
  write('changed.txt')
  remove('deleted.txt')
  write('large.txt')
  const output = check(1)
  assert.ok(output.includes('token · index · changed.txt'))
  assert.ok(output.includes('token · index · deleted.txt'))
  assert.ok(output.includes('review index file · large.txt'))
})

test('inspect untracked files without scanning ignored local material', t => {
  const { write, check } = fixture(t)
  write('input/local.txt', marker)
  check(0)
  write('new.txt', marker)
  assert.ok(check(1).includes('token · working · new.txt'))
})

test('redact sensitive file names and invalid manifest excerpts', t => {
  const { write, check } = fixture(t)
  write(marker + '.txt')
  write(manifest, marker)
  const output = check(1)
  assert.ok(output.includes('review sensitive file name'))
  assert.ok(output.includes('missing or invalid model download table · working'))
})

test('reject an index symlink even when the local path is a regular file', t => {
  const { write, git, check } = fixture(t)
  write('linked.txt')
  const id = git('rev-parse', ':' + table)
  git('update-index', '--add', '--cacheinfo', '120000,' + id + ',linked.txt')
  assert.ok(check(1).includes('review index file · linked.txt'))
})

test('read both parts of the download table from the same snapshot', t => {
  const { write, git, check, snapshot } = fixture(t)
  write(table, 'missing row')
  git('add', '--', table)
  snapshot()
  write(table, row)
  assert.ok(check(1).includes('model download table mismatch · index'))
  git('add', '--', table)
  check(0)
  assert.ok(check(1, '--revision', 'HEAD').includes('model download table mismatch · revision'))
})

test('check the chosen commit and every local ref after cleanup', t => {
  const { write, git, check, snapshot } = fixture(t)
  snapshot()
  write('old.txt', marker)
  write('staging/private.txt')
  git('add', '-f', '--', 'old.txt', 'staging/private.txt')
  const old = snapshot(marker, 'refs/heads/other')
  git('restore', '--source=HEAD', '--staged', '--worktree', '--', 'old.txt', 'staging/private.txt')
  check(0, '--revision', 'HEAD')
  for (const [scope, args] of [['revision', ['--revision', old]], ['history', ['--history']]]) {
    const output = check(1, ...args)
    assert.ok(output.includes('token · ' + scope + ' commit'))
    assert.ok(output.includes('token · ' + scope + ' · old.txt'))
    assert.ok(output.includes('review ' + scope + ' file · staging/private.txt'))
  }
})

test('require the model list in the index and release commit even if it exists locally', t => {
  const { git, check, snapshot } = fixture(t)
  git('rm', '--quiet', '--cached', '--', manifest)
  assert.ok(check(1).includes('missing or invalid model download table · index'))
  snapshot()
  git('add', '--', manifest)
  assert.ok(check(1, '--revision', 'HEAD').includes('missing or invalid model download table · revision'))
})

test('a clean complete checkout passes and a shallow history fails closed', t => {
  const { write, check, snapshot } = fixture(t)
  const id = snapshot()
  check(0, '--revision', 'HEAD', '--history')
  write('.git/shallow', id + '\n')
  assert.ok(check(1, '--history').includes('Full local history is required'))
})
