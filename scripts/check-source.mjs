// The working tree and the index can contain different bytes at the same path.
// --revision adds a release commit. --history includes all local refs.
import { spawnSync } from 'node:child_process'
import { lstatSync, readFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'
import { parseArgs } from 'node:util'

const root = fileURLToPath(new URL('../', import.meta.url))
const { values } = parseArgs({ options: { revision: { type: 'string' }, history: { type: 'boolean' } } })
function run(args, input) {
  const result = spawnSync('git', args, {
    cwd: root, input, windowsHide: true, maxBuffer: 32 * 1024 * 1024,
    env: { ...process.env, GIT_NO_LAZY_FETCH: '1', GIT_NO_REPLACE_OBJECTS: '1' }
  })
  // Never print a failing command's input, Git diagnostics or decoded file contents.
  if (result.error || (result.status !== 0 && !(args[0] === 'check-ignore' && result.status === 1))) {
    throw new Error('git ' + args[0] + ' failed. Check the revision and local Git objects.')
  }
  return result.stdout
}
const git = (...args) => run(args).toString('utf8')
const paths = output => output.split('\0').filter(Boolean)

// Protect these paths even if an older revision or a local edit lacks the ignore rules.
const excluded = [
  /(?:^|\/)(?:\.runtime|\.local|\.venv[^/]*|venv|tmp|target|node_modules|projects|originals|backups|private|exports|models|ComfyUI|inputs?|outputs?|refs|evidence|staging)(?:\/|$)/i,
  /(?:^|\/)(?:settings\.json|generation-trials\.json|settings-recovery-[^/]*\.json|\.env(?:\.[^/]*)?)$/i,
  /^(?:01_Requirements|02_Design|03_Codex_Start)_KO\.md$/i,
  /\.(?:safetensors|gguf|sqlite|db)[^/]*$|\.(?:onnx|pt|pth|ckpt|exe|msi|msix|dll|bin|zip|7z|pfx|p12|pem|key|log|part|env|download|crdownload)$/i
]
const checks = [
  ['private key', /-----BEGIN (?:[A-Z0-9 ]+ )?PRIVATE KEY-----/],
  ['token', /\b(?:github_pat_[\w]{40,}|gh[pousr]_[\w]{30,}|hf_[\w]{24,}|sk-(?:proj-)?[\w-]{28,}|AKIA[A-Z0-9]{16})\b/],
  // Exclude the exact example.org dummy used by the rejected-URL regression test.
  ['credential URL', /https?:\/\/(?!user:secret@example\.org\b)[^\s/:@]+:[^\s/@]+@/i],
  ['personal path', /(?:[a-z]:[\\/]+Users[\\/]+|\/(?:Users|home)\/)[\p{L}\d_.-]+[\\/]/iu],
  ['LFS pointer', /^version https:\/\/git-lfs\.github\.com\/spec\/v1/m]
]
const findings = new Set()
const modelFile = 'scripts/models.json'
const guideFile = 'docs/runtime.md'
const tables = new Map()
const maxSize = 1_000_000

function inspect(label, text) {
  for (const [name, pattern] of checks) {
    if (pattern.test(text)) findings.add(name + ' · ' + label)
  }
}

function safeName(file) {
  if (checks.some(([, pattern]) => pattern.test(file))) {
    findings.add('review sensitive file name')
    return '[redacted]'
  }
  return file.replace(/[\r\n]/g, '?')
}

function inspectFile(scope, file, text) {
  inspect(scope + ' · ' + safeName(file), text)
  if (scope !== 'history' && (file === modelFile || file === guideFile)) {
    if (!tables.has(scope)) tables.set(scope, new Map())
    tables.get(scope).set(file, text)
  }
}

// Use both files from the same snapshot. Never print JSON parse errors with file excerpts.
function checkTable(scope) {
  const files = tables.get(scope)
  try {
    const models = JSON.parse(files.get(modelFile))
    const guide = files.get(guideFile).split(/\r?\n/)
    if (!Array.isArray(models) || !models.length) throw new Error()
    for (const { subdir, filename, bytes, sha256, url } of models) {
      const link = '[' + filename + '](' + url + ')'
      if (!guide.some(line => line.includes(link) && line.includes('`' + subdir + '/`') &&
          line.includes(String(bytes)) && line.includes(sha256))) {
        findings.add('model download table mismatch · ' + scope + ' · ' + guideFile)
      }
    }
  } catch {
    findings.add('missing or invalid model download table · ' + scope)
  }
}

// Git's index uses "mode oid stage", while ls-tree uses "mode type oid".
const objects = new Map()
const candidates = new Set(paths(git('ls-files', '--cached', '--others', '--exclude-standard', '-z')))
const names = new Set(candidates)
function collect(scope, entries) {
  for (const entry of entries) {
    const tab = entry.indexOf('\t')
    const [mode, middle, last] = entry.slice(0, tab).split(' ')
    const file = entry.slice(tab + 1)
    const index = scope === 'index'
    if (!/^100(644|755)$/.test(mode) || (index ? last !== '0' : middle !== 'blob')) {
      findings.add('review ' + scope + ' file · ' + safeName(file))
      continue
    }
    names.add(file)
    const id = index ? middle : last
    if (!objects.has(id)) objects.set(id, new Map())
    objects.get(id).set(scope + '\0' + file, { scope, file })
  }
}

const index = paths(git('ls-files', '--stage', '-z'))
collect('index', index)
console.log('Working tree candidates:', candidates.size, 'Index entries:', index.length)

const revision = values.revision === undefined ? null :
  git('rev-parse', '--verify', '--end-of-options', values.revision + '^{commit}').trim()
function collectCommit(scope, commit) {
  inspect(scope + ' commit · ' + commit, git('show', '-s', '--format=%B', commit))
  collect(scope, paths(git('ls-tree', '-rz', commit)))
}
if (revision) {
  collectCommit('revision', revision)
  console.log('Release commit:', revision)
}
if (values.history) {
  if (git('rev-parse', '--is-shallow-repository').trim() === 'true') {
    throw new Error('Full local history is required for --history')
  }
  const commits = git('rev-list', '--all', ...(revision ? [revision] : [])).split('\n').filter(Boolean)
  for (const commit of commits) collectCommit('history', commit)
  console.log('Commits:', commits.length)
}

// --no-index also checks force-added files. Reapply today's ignore rules to old paths.
const ignored = new Set(names.size ? paths(run(['check-ignore', '--no-index', '-z', '--stdin'],
  [...names].join('\0') + '\0').toString('utf8')) : [])
function allowed(scope, file, size) {
  if (ignored.has(file) || excluded.some(pattern => pattern.test(file)) || size > maxSize) {
    findings.add('review ' + scope + ' file · ' + safeName(file))
    return false
  }
  return true
}

for (const file of candidates) {
  const path = root + file
  const info = lstatSync(path, { throwIfNoEntry: false })
  if (!info) continue // Index contents are still checked after a local deletion.
  if (!info.isFile()) findings.add('review working file · ' + safeName(file))
  else if (allowed('working', file, info.size)) inspectFile('working', file, readFileSync(path, 'utf8'))
}

// Check sizes before loading content, including for staged multi-GB weights.
// One blob may be used at multiple paths or in more than one snapshot.
const ids = [...objects.keys()]
const batch = (option, keys) => run(['cat-file', option], keys.join('\n') + '\n')
const metadata = ids.length ? batch('--batch-check', ids).toString('ascii').split('\n') : []
const readable = []
for (const [i, id] of ids.entries()) {
  const [oid, type, size] = metadata[i].split(' ')
  if (oid !== id || type !== 'blob' || !/^\d+$/.test(size)) throw new Error('Invalid Git blob metadata')
  const uses = objects.get(id)
  for (const [key, { scope, file }] of uses) {
    if (!allowed(scope, file, Number(size))) uses.delete(key)
  }
  if (uses.size) readable.push(id)
}
for (let i = 0; i < readable.length; i += 20) {
  const keys = readable.slice(i, i + 20)
  const bytes = batch('--batch', keys)
  let offset = 0
  for (const id of keys) {
    const end = bytes.indexOf(10, offset)
    const [oid, type, size] = bytes.toString('ascii', offset, end).split(' ')
    offset = end + 1 + Number(size)
    if (oid !== id || type !== 'blob' || bytes[offset] !== 10) throw new Error('Invalid Git blob')
    const text = bytes.toString('utf8', end + 1, offset)
    for (const { scope, file } of objects.get(id).values()) inspectFile(scope, file, text)
    offset++
  }
}
console.log('Distinct Git file contents:', readable.length)
checkTable('working')
// If either side is staged, verify the pair without falling back to local files.
if (tables.has('index')) checkTable('index')
if (revision) checkTable('revision')
for (const finding of findings) console.error(finding)
if (findings.size) process.exitCode = 1
else console.log('No matching source release warnings.')
