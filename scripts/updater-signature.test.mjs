/**
 * protects=the last check of a release archive; fails_when=an archive passes that
 * installed copies would refuse; no_claim=the signature that `tauri signer` writes,
 * which `createSigner` stands in for.
 */
import assert from 'node:assert/strict'
import { createHash, generateKeyPairSync, sign } from 'node:crypto'
import { test } from 'node:test'

import { verifyUpdate } from './updater-signature.mjs'

const ARCHIVE = Buffer.from('archive of version 2.1.0')

/** Creates a key pair and signs like `tauri signer sign --app-version`. */
function createSigner(keyId) {
  const { publicKey, privateKey } = generateKeyPairSync('ed25519')
  const rawKey = publicKey.export({ format: 'der', type: 'spki' }).subarray(-32)
  const encode = (...lines) => Buffer.from(lines.join('\n')).toString('base64')

  return {
    publicKey: encode(
      'untrusted comment: minisign public key',
      Buffer.concat([Buffer.from(`Ed${keyId}`), rawKey]).toString('base64'),
      '',
    ),
    sign(archive, comment) {
      const digest = createHash('blake2b512').update(archive).digest()
      const value = sign(null, digest, privateKey)
      const signedComment = Buffer.concat([value, Buffer.from(comment)])
      return encode(
        'untrusted comment: signature from tauri secret key',
        Buffer.concat([Buffer.from(`ED${keyId}`), value]).toString('base64'),
        `trusted comment: ${comment}`,
        sign(null, signedComment, privateKey).toString('base64'),
        '',
      )
    },
  }
}

const COMMENT = 'timestamp:1\tfile:Signage.app.tar.gz\tversion:2.1.0'
const signer = createSigner('AAAAAAAA')
const update = {
  archive: ARCHIVE,
  signature: signer.sign(ARCHIVE, COMMENT),
  publicKey: signer.publicKey,
  version: '2.1.0',
}

test('a release signed with the key in the app passes', () => {
  assert.doesNotThrow(() => verifyUpdate(update))
})

test('a release signed with another key stops', () => {
  const other = createSigner('BBBBBBBB')

  assert.throws(
    () => verifyUpdate({ ...update, signature: other.sign(ARCHIVE, COMMENT) }),
    /a key the app does not know/,
  )
})

test('another key with the same key ID stops too', () => {
  const other = createSigner('AAAAAAAA')

  assert.throws(
    () => verifyUpdate({ ...update, signature: other.sign(ARCHIVE, COMMENT) }),
    /does not match the archive/,
  )
})

test('an archive changed after signing stops', () => {
  assert.throws(
    () => verifyUpdate({ ...update, archive: Buffer.from('changed') }),
    /does not match the archive/,
  )
})

test('an archive of an older version cannot be released as a new one', () => {
  assert.throws(
    () => verifyUpdate({ ...update, version: '2.2.0' }),
    /not for version 2\.2\.0/,
  )
})
