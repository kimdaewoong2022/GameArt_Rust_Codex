// Check candidate source files without printing matched text. --history includes all local refs.
import { execFileSync } from 'node:child_process'
import { existsSync, lstatSync, readFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'

const root = fileURLToPath(new URL('../', import.meta.url))
const git = (...args) => execFileSync('git', args, {
  cwd: root, encoding: 'utf8', windowsHide: true, maxBuffer: 32 * 1024 * 1024
})
const excluded = /(?:^|\/)(?:\.runtime|\.local|\.venv[^/]*|tmp|target|node_modules|projects|originals|backups|private|exports|models|ComfyUI|\.env(?:\.[^/]*)?)(?:\/|$)|\.(?:safetensors|gguf|sqlite\d*|db)(?:[.-].*)?$|\.(?:onnx|pt|pth|ckpt|exe|msi|msix|dll|bin|zip|7z|pfx|p12|pem|key|log|part)$/i
const checks = [
  ['private key', /-----BEGIN (?:[A-Z0-9 ]+ )?PRIVATE KEY-----/],
  ['token', /\b(?:github_pat_[\w]{40,}|gh[pousr]_[\w]{30,}|hf_[\w]{24,}|sk-(?:proj-)?[\w-]{28,}|AKIA[A-Z0-9]{16})\b/],
  // Exclude the exact example.org dummy used by the rejected-URL regression test.
  ['credential URL', /https?:\/\/(?!user:secret@example\.org\b)[^\s/:@]+:[^\s/@]+@/i],
  ['personal path', /(?:[a-z]:[\\/]+Users[\\/]+|\/(?:Users|home)\/)[\p{L}\d_.-]+[\\/]/iu],
  ['LFS pointer', /^version https:\/\/git-lfs\.github\.com\/spec\/v1/m]
]
const findings = new Set()
// Validate the public download table offline against the list used by the app and setup.
const models = JSON.parse(readFileSync(root + 'scripts/models.json', 'utf8'))
const guide = readFileSync(root + 'docs/runtime.md', 'utf8').split(/\r?\n/)
for (const { subdir, filename, bytes, sha256, url } of models) {
  const link = '[' + filename + '](' + url + ')'
  if (!guide.some(line => line.includes(link) && line.includes('`' + subdir + '/`') &&
      line.includes(String(bytes)) && line.includes(sha256))) {
    findings.add('model download table mismatch · docs/runtime.md · ' + subdir)
  }
}

function inspect(label, text) {
  for (const [name, pattern] of checks) {
    if (pattern.test(text)) findings.add(name + ' · ' + label)
  }
}

const files = git('ls-files', '--cached', '--others', '--exclude-standard', '-z').split('\0').filter(Boolean)
for (const file of files) {
  const path = root + file
  if (!existsSync(path)) continue // tracked deletion
  const info = lstatSync(path)
  if (excluded.test(file) || !info.isFile() || info.size > 1_000_000) {
    findings.add('review file · ' + file)
    continue
  }
  inspect(file, readFileSync(path, 'utf8'))
}
console.log('Working tree candidates:', files.length)
if (process.argv.includes('--history')) {
  if (git('rev-parse', '--is-shallow-repository').trim() === 'true') {
    throw new Error('Full local history is required for --history')
  }
  const blobs = new Set()
  const commits = git('rev-list', '--all').trim().split('\n').filter(Boolean)
  for (const commit of commits) {
    inspect(commit, git('show', '-s', '--format=%B', commit))
    for (const entry of git('ls-tree', '-rlz', commit).split('\0')) {
      if (!entry) continue
      const [mode, type, id, size] = entry.slice(0, entry.indexOf('\t')).split(/\s+/)
      const file = entry.slice(entry.indexOf('\t') + 1)
      if (excluded.test(file) || type !== 'blob' || mode === '120000' || Number(size) > 1_000_000) {
        findings.add('review historical file · ' + file)
      } else {
        blobs.add(id)
      }
    }
  }
  // Batch bounded blobs to avoid starting one process per historical file on Windows.
  const ids = [...blobs]
  for (let i = 0; i < ids.length; i += 20) {
    const batch = ids.slice(i, i + 20)
    const bytes = execFileSync('git', ['cat-file', '--batch'], {
      cwd: root, input: batch.join('\n') + '\n', windowsHide: true, maxBuffer: 24 * 1024 * 1024
    })
    let offset = 0
    for (const id of batch) {
      const end = bytes.indexOf(10, offset)
      const [oid, type, size] = bytes.toString('ascii', offset, end).trim().split(' ')
      if (oid !== id || type !== 'blob') throw new Error('Invalid git object ' + id)
      offset = end + 1 + Number(size)
      inspect(id, bytes.toString('utf8', end + 1, offset))
      offset++
    }
  }
  console.log('Commits:', commits.length, 'Distinct file contents:', blobs.size)
}
for (const finding of findings) console.error(finding)
if (findings.size) process.exitCode = 1
else console.log('No matching source release warnings.')
