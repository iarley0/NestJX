const assert = require('node:assert/strict')
const { execFileSync } = require('node:child_process')
const { readdirSync } = require('node:fs')
const { name, version, optionalDependencies } = require('../packages/native/package.json')

const [, , cwd = 'tarballs', target] = process.argv
const adapter = 'nestjx'
const platforms = Object.keys(optionalDependencies)
assert.equal(platforms.length, 7)
for (const platform of platforms) assert.equal(optionalDependencies[platform], version, platform)
const expected = new Set([name, adapter, ...(target ? [`${name}-${target}`] : platforms)])

const tar = (...args) => execFileSync('tar', args, { cwd, encoding: 'utf8' })
for (const file of readdirSync(cwd).filter(file => file.endsWith('.tgz'))) {
  const manifest = tar('-xOf', file, 'package/package.json')
  assert.doesNotMatch(manifest, /workspace:|file:/, file)
  const pkg = JSON.parse(manifest)
  assert.ok(expected.delete(pkg.name), pkg.name)
  assert.equal(pkg.version, version)
  const packageName = pkg.name.startsWith('@') ? pkg.name.slice(1).replace('/', '-') : pkg.name
  assert.equal(file, `${packageName}-${version}.tgz`)
  const files = ['package.json', 'README.md', 'LICENSE']
  if (pkg.name === name) {
    assert.deepEqual(pkg.optionalDependencies, optionalDependencies)
    files.push('binding.d.ts', 'dist/index.js', 'dist/index.d.ts')
  } else if (pkg.name === adapter) {
    assert.equal(pkg.dependencies[name], version)
    files.push('dist/index.js', 'dist/index.d.ts', 'dist/http.js', 'dist/http.d.ts')
  } else {
    assert.ok(platforms.includes(pkg.name), pkg.name)
    const triple = pkg.name.slice(name.length + 1)
    const [os, cpu, libc] = triple.split('-')
    assert.deepEqual(pkg.os, [os])
    assert.deepEqual(pkg.cpu, [cpu])
    if (os === 'linux') assert.deepEqual(pkg.libc, [libc === 'gnu' ? 'glibc' : libc])
    assert.equal(pkg.main, `nestjx.${triple}.node`)
    files.push(pkg.main)
  }
  const entries = tar('-tzf', file).trim().split(/\r?\n/)
  assert.deepEqual(entries.sort(), files.map(path => `package/${path}`).sort(), file)
  console.log('Verified', file)
}
assert.equal(expected.size, 0, [...expected].join(', '))
