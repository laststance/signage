/**
 * protects=the manifests both updaters read; fails_when=a URL, hash, size or
 * signature is wrong or an architecture is missing; no_claim=GitHub hosting.
 */
import assert from 'node:assert/strict'
import { test } from 'node:test'

import { buildLatestJson, buildLatestMacYml } from './manifests.mjs'

const RELEASE = { version: '2.0.0', releaseDate: '2026-12-31T00:00:00.000Z' }

test('Signage 2.x finds the archive for its own architecture', () => {
  // Act
  const text = buildLatestJson({
    ...RELEASE,
    archives: [
      { arch: 'arm64', name: 'Signage-2.0.0-arm64.app.tar.gz', signature: 'A' },
      { arch: 'x64', name: 'Signage-2.0.0-x64.app.tar.gz', signature: 'B' },
    ],
  })

  // Assert
  assert.deepEqual(JSON.parse(text), {
    version: '2.0.0',
    pub_date: '2026-12-31T00:00:00.000Z',
    platforms: {
      'darwin-aarch64': {
        signature: 'A',
        url: 'https://github.com/laststance/signage/releases/download/v2.0.0/Signage-2.0.0-arm64.app.tar.gz',
      },
      'darwin-x86_64': {
        signature: 'B',
        url: 'https://github.com/laststance/signage/releases/download/v2.0.0/Signage-2.0.0-x64.app.tar.gz',
      },
    },
  })
})

test('Signage 1.x finds both ZIP files, with the Intel one as the main path', () => {
  // Act
  const text = buildLatestMacYml({
    ...RELEASE,
    files: [
      { name: 'Signage-2.0.0-arm64-mac.zip', sha512: 'aa==', size: 10 },
      { name: 'Signage-2.0.0-mac.zip', sha512: 'bb==', size: 20 },
      { name: 'signage-2.0.0-arm64.dmg', sha512: 'cc==', size: 30 },
    ],
  })

  // Assert
  assert.equal(
    text,
    `version: 2.0.0
files:
  - url: Signage-2.0.0-arm64-mac.zip
    sha512: aa==
    size: 10
  - url: Signage-2.0.0-mac.zip
    sha512: bb==
    size: 20
  - url: signage-2.0.0-arm64.dmg
    sha512: cc==
    size: 30
path: Signage-2.0.0-mac.zip
sha512: bb==
minimumSystemVersion: 22.0.0
releaseDate: '2026-12-31T00:00:00.000Z'
`,
  )
})

for (const [missing, name] of [
  ['the Intel ZIP', 'Signage-2.0.0-arm64-mac.zip'],
  ['the arm64 ZIP', 'Signage-2.0.0-mac.zip'],
]) {
  test(`a release without ${missing} stops, since some 1.x installs would break`, () => {
    const files = [{ name, sha512: 'aa==', size: 10 }]

    assert.throws(
      () => buildLatestMacYml({ ...RELEASE, files }),
      /one ZIP file per architecture/,
    )
  })
}
