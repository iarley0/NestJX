#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
tmp="$(mktemp -d "${TMPDIR:-/tmp}/nestjx-consumer.XXXXXX")"
trap 'rm -rf "$tmp"' EXIT

target=$(node -p 'process.platform + "-" + process.arch + (process.platform === "linux" ? (process.report.getReport().header.glibcVersionRuntime ? "-gnu" : "-musl") : process.platform === "win32" ? "-msvc" : "")')
version=$(node -p 'require("./packages/native/package.json").version')
if [[ "${1:-}" == --packed ]]; then
  for package in native "native-$target" platform-rust; do
    cp "${2:?Expected archive directory}/nestjx-$package-$version.tgz" "$tmp/"
  done
  shift 2
else
  bun run --cwd packages/native napi create-npm-dirs
  platform="packages/native/npm/$target"
  mkdir "$tmp/native" "$tmp/adapter" "$tmp/binary"
  cp -R packages/native/{package.json,dist,binding.d.ts} README.md LICENSE "$tmp/native/"
  cp -R packages/platform-rust/{package.json,dist,README.md} LICENSE "$tmp/adapter/"
  cp "$platform"/{package.json,README.md} "packages/native/nestjx.$target.node" LICENSE "$tmp/binary/"
  for dir in native adapter binary; do
    (cd "$tmp/$dir" && npm pack --silent --pack-destination ..)
  done
fi
node scripts/verify-tarballs.cjs "$tmp" "$target"

(
cd "$tmp"
tar -xzf "nestjx-native-$version.tgz"
for problem in missing incompatible; do
  if [[ "$problem" == incompatible ]]; then
    echo invalid > "package/nestjx.$target.node"
  fi
  if error=$(node package/dist/index.js 2>&1); then exit 1; fi
  [[ "$error" == *"Missing or incompatible NestJX native binding"* && "$error" == *"@nestjx/native-$target"* ]] || { echo "$error"; exit 1; }
  echo "$problem binding diagnostic passed for $target"
done

mkdir app
cd app
cat > package.json <<JSON
{
  "private": true,
  "devDependencies": {
    "@types/node": "24.19.5",
    "typescript": "7.1.2"
  },
  "overrides": {
    "@nestjx/native": "file:../nestjx-native-$version.tgz",
    "@nestjx/native-$target": "file:../nestjx-native-$target-$version.tgz"
  },
  "dependencies": {
    "@nestjx/platform-rust": "file:../nestjx-platform-rust-$version.tgz",
    "@nestjs/common": "12.7.2",
    "@nestjs/core": "12.7.2",
    "reflect-metadata": "0.2.2",
    "rxjs": "7.8.2"
  }
}
JSON
bun install --ignore-scripts
cat > consumer.mts <<'TS'
import { RustAdapter } from '@nestjx/platform-rust'
const adapter = new RustAdapter({ maxConcurrentRequests: 128 })
const active: number | undefined = adapter.metrics()?.active
TS
bun run tsc --strict --noEmit --target ES2024 --module NodeNext --types node consumer.mts
cat > consumer.mjs <<'JS'
import 'reflect-metadata'
import assert from 'node:assert/strict'
import { Body, Controller, Get, Module, Post } from '@nestjs/common'
import { NestFactory } from '@nestjs/core'
import { RustAdapter } from '@nestjx/platform-rust'

class SmokeController {
  get() { return { ok: true } }
  post(body) { return body }
}
Controller()(SmokeController)
Get('')(SmokeController.prototype, 'get', Object.getOwnPropertyDescriptor(SmokeController.prototype, 'get'))
Body()(SmokeController.prototype, 'post', 0)
Post('post')(SmokeController.prototype, 'post', Object.getOwnPropertyDescriptor(SmokeController.prototype, 'post'))
class SmokeModule {}
Module({ controllers: [SmokeController] })(SmokeModule)

const app = await NestFactory.create(SmokeModule, new RustAdapter(), { logger: false, abortOnError: false })
await app.listen(0, '127.0.0.1')
const base = await app.getUrl()
try {
  const get = await fetch(base)
  assert.equal(get.status, 200)
  assert.deepEqual(await get.json(), { ok: true })
  const post = await fetch(`${base}/post`, {
    method: 'POST', headers: { 'content-type': 'application/json' }, body: '{"posted":true}'
  })
  assert.equal(post.status, 201)
  assert.deepEqual(await post.json(), { posted: true })
} finally {
  await app.close()
}
await assert.rejects(fetch(base, { signal: AbortSignal.timeout(2000) }))
console.log(`${process.versions.bun ? 'Bun ' + process.versions.bun : 'Node ' + process.version} GET 200 POST 201 shutdown OK`)
JS
node consumer.mjs
bun consumer.mjs
)
if [[ -n "${1:-}" ]]; then
  mkdir -p "$1"
  cp "$tmp"/*.tgz "$1/"
fi
