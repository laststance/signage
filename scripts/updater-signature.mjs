/**
 * Checks an updater signature the way installed copies of Signage will.
 *
 * `scripts/release-mac.mjs` runs this before it writes the manifests. A release
 * signed with another key would pass every Apple check, and no installed copy
 * could update to it.
 */
import { createHash, createPublicKey, verify } from 'node:crypto'

/** DER header that turns 32 raw bytes into an Ed25519 public key. */
const ED25519_HEADER = Buffer.from('302a300506032b6570032100', 'hex')

/** Decodes the Base64 text that Tauri puts around a minisign file. */
const decodeMinisignLines = (text) =>
  Buffer.from(text.trim(), 'base64').toString('utf8').split('\n')

/**
 * Verifies one updater archive.
 *
 * @param {object} update
 * @param {Buffer} update.archive - Content of the `.app.tar.gz` file.
 * @param {string} update.signature - Content of its `.sig` file.
 * @param {string} update.publicKey - `plugins.updater.pubkey` in `tauri.conf.json`.
 * @param {string} update.version - Version the signature must name.
 * @throws When the key, the archive or the version does not match.
 */
export function verifyUpdate({ archive, signature, publicKey, version }) {
  // minisign files: algorithm (2 bytes), key ID (8 bytes), then the value.
  const key = Buffer.from(decodeMinisignLines(publicKey)[1], 'base64')
  const [, signatureLine, commentLine, commentSignatureLine] =
    decodeMinisignLines(signature)
  const signed = Buffer.from(signatureLine, 'base64')
  const comment = commentLine.replace(/^trusted comment: /, '')

  if (!key.subarray(2, 10).equals(signed.subarray(2, 10))) {
    throw new Error('The archive is signed with a key the app does not know')
  }

  const ed25519Key = createPublicKey({
    key: Buffer.concat([ED25519_HEADER, key.subarray(10)]),
    format: 'der',
    type: 'spki',
  })
  const value = signed.subarray(10)
  const digest = createHash('blake2b512').update(archive).digest()
  if (!verify(null, digest, ed25519Key, value)) {
    throw new Error('The signature does not match the archive')
  }

  // The second signature covers the comment, which carries the version.
  const commentIsSigned = verify(
    null,
    Buffer.concat([value, Buffer.from(comment)]),
    ed25519Key,
    Buffer.from(commentSignatureLine, 'base64'),
  )
  const versions = comment
    .split('\t')
    .filter((part) => part.startsWith('version:'))
  if (!commentIsSigned || versions[0] !== `version:${version}`) {
    throw new Error(`The signature is not for version ${version}: ${comment}`)
  }
}
