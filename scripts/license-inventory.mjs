// Reads package metadata, never installs, imports or executes dependencies.
import { execFileSync } from 'node:child_process'
import { readFileSync, writeFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'
import assert from 'node:assert/strict'

const root = fileURLToPath(new URL('../', import.meta.url))
const read = path => readFileSync(root + path, 'utf8').replaceAll('\r\n', '\n')
const check = process.argv.includes('--check')
const run = (cmd, args) => execFileSync(cmd, args, {
  cwd: root, encoding: 'utf8', maxBuffer: 32 * 1024 * 1024, windowsHide: true
})
const escape = cell => String(cell).replaceAll('|', '&#124;').replaceAll('<', '&lt;').replaceAll('>', '&gt;').replace(/\s+/g, ' ').trim()
const link = (base, name, version, divider = '/') =>
  '[' + name + '](' + base + name + divider + version + ')'

function table(title, rows) {
  const lines = rows.map(row => '| ' + row.map(escape).join(' | ') + ' |').sort()
  return ['## ' + title + ' · ' + lines.length + '건', '',
    '| 출처 | 버전 | 라이선스 표기 | 범위 |', '|---|---|---|---|', ...lines, ''].join('\n')
}

function write(file, title, sections) {
  const data = ['# ' + title, '', '[작성 기준과 확인 사항](licenses.md) · scripts/license-inventory.mjs로 생성', '',
    ...sections].join('\n')
  if (check) {
    if (data !== read(file)) throw new Error(file + ' 갱신 필요')
  } else {
    writeFileSync(root + file, data)
  }
  console.log(file, check ? '일치' : '작성')
}

const metadata = JSON.parse(run('cargo', ['metadata', '--locked', '--offline', '--format-version', '1',
  '--filter-platform', 'x86_64-pc-windows-msvc', '--features', 'gameart/custom-protocol']))
const members = new Set(metadata.workspace_members)
const resolved = new Set(metadata.resolve.nodes.map(node => node.id))
const cargo = metadata.packages.filter(p => !members.has(p.id) && resolved.has(p.id)).map(p => {
  assert.equal(p.source, 'registry+https://github.com/rust-lang/crates.io-index', '출처를 확인하세요. ' + p.name)
  return [link('https://crates.io/crates/', p.name, p.version), p.version,
    p.license || '원문 확인 필요', 'Windows x64']
})
const lock = JSON.parse(read('apps/desktop/package-lock.json'))
assert.equal(lock.lockfileVersion, 3)
const npm = Object.entries(lock.packages).filter(([path]) => path).map(([path, p]) => {
  const name = p.name || path.split('node_modules/').at(-1)
  assert.match(name, /^(?:@[\w.-]+\/)?[\w.-]+$/)
  assert.ok(p.resolved.startsWith('https://registry.npmjs.org/'), '출처를 확인하세요. ' + name)
  return [link('https://www.npmjs.com/package/', name, p.version, '/v/'), p.version,
    p.license || '원문 확인 필요', (p.dev ? '개발' : '앱') + (p.optional ? ' · 선택' : '')]
})
write('docs/app-licenses.md', '앱 의존성 목록', [table('Cargo', cargo), table('npm', npm)])

if (process.argv.includes('--comfy')) {
  const python = root + '.runtime/venv/Scripts/python.exe'
  const installed = JSON.parse(run(python, ['-I', '-c', `
import importlib.metadata as m, json, pathlib
rows = []
for line in pathlib.Path('scripts/comfy-constraints.txt').read_text().splitlines():
    if not line or line.startswith('#'):
        continue
    name, version = line.split('==')
    package = m.distribution(name)
    if version != package.version:
        raise ValueError(name + ' mismatched version')
    fields = package.metadata
    license = fields.get('License-Expression') or fields.get('License', '')
    source = '패키지 표기'
    if not license or len(license)>120:
        license = ' / '.join(c.split(' :: ')[-1] for c in fields.get_all('Classifier', []) if c.startswith('License :: '))
        source = '분류자'
    if not license:
        license, source = '원문 확인 필요', '별도 검토'
    rows.append([name, version, license, source])
print(json.dumps(rows))
`]))
  const rows = installed.map(([name, version, license, source]) => {
    const base = version.endsWith('+cu130') ? 'https://download.pytorch.org/whl/cu130/' : 'https://pypi.org/project/'
    return [link(base, name, base.includes('pytorch.org') ? '' : version), version, license, source]
  })
  write('docs/comfy-licenses.md', 'ComfyUI 가상 환경 의존성 목록', [table('Python', rows)])
}
