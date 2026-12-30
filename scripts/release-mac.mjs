/**
 * Builds the signed and notarized release files for macOS into `dist/`.
 *
 * `pnpm build:mac` runs this for both architectures. Tauri can sign, but it
 * cannot notarize with a notarytool keychain profile, so the bundling from
 * there on happens here:
 *
 *   app  -> sign -> notarize -> staple -> ZIP, updater archive, DMG
 *   DMG  -> sign -> notarize -> staple
 *
 * When one architecture fails, run its own command again, for example
 * `pnpm build:mac:apple`. The files of the other one stay in `dist/`. The
 * script writes the manifests once both are complete and from the same commit.
 *
 * Needs:
 * - `APPLE_KEYCHAIN_PROFILE`: notarytool profile, for example `signage-notarize`.
 * - One "Developer ID Application" identity, or `APPLE_SIGNING_IDENTITY`.
 * - The updater key in `~/.tauri/signage.key`, or
 *   `TAURI_SIGNING_PRIVATE_KEY_PATH`.
 * - The key password in the login keychain (service `signage-updater-key`), or
 *   `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`.
 */
import { execFile, spawn } from 'node:child_process'
import { createHash } from 'node:crypto'
import { existsSync, readFileSync } from 'node:fs'
import * as fs from 'node:fs/promises'
import { homedir, tmpdir } from 'node:os'
import { basename, dirname, join } from 'node:path'
import { setTimeout as sleep } from 'node:timers/promises'
import { promisify } from 'node:util'

import { buildLatestJson, buildLatestMacYml } from './manifests.mjs'
import { verifyUpdate } from './updater-signature.mjs'

const ROOT = join(import.meta.dirname, '..')
const DIST = join(ROOT, 'dist')
const LATEST_JSON = join(DIST, 'latest.json')
const LATEST_MAC_YML = join(DIST, 'latest-mac.yml')
const TARGETS = { arm64: 'aarch64-apple-darwin', x64: 'x86_64-apple-darwin' }

/** Installed copies refuse an update that another Team signed. */
const TEAM_ID = '895TNMSCMH'

/** With these set, Tauri would notarize too. */
const TAURI_NOTARIZE_VARIABLES = [
  'APPLE_ID',
  'APPLE_PASSWORD',
  'APPLE_TEAM_ID',
  'APPLE_API_KEY',
  'APPLE_API_ISSUER',
  'APPLE_API_KEY_PATH',
]

/** Runs a command and returns its output. */
const capture = async (command, ...args) => {
  const { stdout } = await promisify(execFile)(command, args, {
    maxBuffer: 1 << 26,
  })
  return stdout
}

/** Runs a command with its output on screen. */
const run = async (env, command, ...args) =>
  new Promise((resolve, reject) => {
    const child = spawn(command, args, { cwd: ROOT, env, stdio: 'inherit' })
    child.on('error', reject)
    child.on('exit', (code) =>
      code === 0
        ? resolve()
        : reject(new Error(`${command} ${args[0]} exited with ${code}`)),
    )
  })

/** Tries again, because Apple's timestamp server sometimes does not answer. */
async function retry(label, task) {
  for (let attempt = 1; ; attempt++) {
    try {
      return await task()
    } catch (error) {
      if (attempt === 5) throw error
      console.warn(`${label} failed (attempt ${attempt}): ${error.message}`)
      await sleep(3000)
    }
  }
}

/** Finds the signing identity, or checks the one from `APPLE_SIGNING_IDENTITY`. */
async function findSigningIdentity(wanted) {
  const list = await capture(
    'security',
    'find-identity',
    '-v',
    '-p',
    'codesigning',
  )
  const found = [
    ...new Set(list.match(/Developer ID Application: [^"]+/g)),
  ].filter((name) => name.endsWith(`(${TEAM_ID})`))
  const matches = wanted ? found.filter((name) => name === wanted) : found
  // Signing with a wrong identity would only fail after a long build.
  if (matches.length !== 1) {
    throw new Error(
      `Set APPLE_SIGNING_IDENTITY to one of: ${found.join(', ') || 'none found'}`,
    )
  }
  return matches[0]
}

async function readKeyPassword() {
  const service = 'signage-updater-key'
  const text = await capture(
    'security',
    'find-generic-password',
    '-s',
    service,
    '-w',
  )
  return text.trimEnd()
}

/** Returns the commit this release is built from. */
async function readCommit() {
  const changes = await capture('git', '-C', ROOT, 'status', '--porcelain')
  if (changes) throw new Error(`Commit these changes first:\n${changes}`)
  return (await capture('git', '-C', ROOT, 'rev-parse', 'HEAD')).trim()
}

/** Finds everything the release needs, so a missing part stops it at once. */
async function preflight() {
  const { APPLE_KEYCHAIN_PROFILE: profile, APPLE_SIGNING_IDENTITY: wanted } =
    process.env
  // Without a profile, Apple would refuse the app after the whole build.
  if (!profile) throw new Error('Set APPLE_KEYCHAIN_PROFILE=signage-notarize')
  await capture('xcrun', 'notarytool', 'history', '--keychain-profile', profile)

  // What `tauri signer sign` reads. Values from the environment win.
  const signerEnv = { ...process.env }
  signerEnv.TAURI_SIGNING_PRIVATE_KEY_PATH ??= join(
    homedir(),
    '.tauri/signage.key',
  )
  signerEnv.TAURI_SIGNING_PRIVATE_KEY_PASSWORD ??= await readKeyPassword()
  await fs.access(signerEnv.TAURI_SIGNING_PRIVATE_KEY_PATH)

  return { profile, identity: await findSigningIdentity(wanted), signerEnv }
}

/** Names every file of one architecture. */
const releasePaths = (arch, version) => ({
  zip: join(
    DIST,
    `Signage-${version}${arch === 'arm64' ? '-arm64' : ''}-mac.zip`,
  ),
  archive: join(DIST, `Signage-${version}-${arch}.app.tar.gz`),
  signature: join(DIST, `Signage-${version}-${arch}.app.tar.gz.sig`),
  dmg: join(DIST, `signage-${version}-${arch}.dmg`),
  // Holds the commit. Written last, so the files above are then complete.
  commitFile: join(DIST, `.${version}-${arch}.commit`),
})

/** Compiles and signs `Signage.app` for one architecture. */
async function buildApp(arch, identity) {
  const env = { ...process.env, APPLE_SIGNING_IDENTITY: identity }
  for (const name of TAURI_NOTARIZE_VARIABLES) delete env[name]
  // Another directory would leave an old app where this script looks for the new.
  env.CARGO_TARGET_DIR = join(ROOT, 'src-tauri/target')
  const target = TARGETS[arch]
  await retry('tauri build', async () =>
    run(env, 'pnpm', 'tauri', 'build', '--target', target, '--bundles', 'app'),
  )
  return join(
    ROOT,
    'src-tauri/target',
    target,
    'release/bundle/macos/Signage.app',
  )
}

/** Sends a file to Apple, waits for the answer and staples the ticket to `target`. */
async function notarize(upload, target, profile) {
  console.log(`Notarizing ${basename(target)}`)
  const credentials = ['--keychain-profile', profile]
  const wait = ['--wait', '--output-format', 'json']
  const answer = JSON.parse(
    await capture(
      'xcrun',
      'notarytool',
      'submit',
      upload,
      ...credentials,
      ...wait,
    ),
  )
  // Apple explains a refusal in a separate log.
  if (answer.status !== 'Accepted') {
    const log = await capture(
      'xcrun',
      'notarytool',
      'log',
      answer.id,
      ...credentials,
    )
    throw new Error(`Apple rejected ${basename(target)}: ${log}`)
  }
  // The ticket can take a moment to reach Apple's servers.
  await retry('stapler', async () =>
    capture('xcrun', 'stapler', 'staple', target),
  )
}

/** Creates a DMG with the app next to a link to the Applications folder. */
async function createDmg(app, dmg, volume) {
  await fs.mkdir(volume)
  await capture('ditto', app, join(volume, 'Signage.app'))
  await fs.symlink('/Applications', join(volume, 'Applications'))
  // Finder reads the window size and icon positions from this file.
  await fs.cp(
    join(ROOT, 'scripts/dmg-layout.DS_Store'),
    join(volume, '.DS_Store'),
  )
  const source = ['-volname', 'Signage', '-srcfolder', volume, '-fs', 'HFS+']
  const format = ['-format', 'UDZO', '-imagekey', 'zlib-level=9']
  await capture('hdiutil', 'create', ...source, ...format, '-ov', dmg)
}

/** Checks the app and the DMG the way macOS does on a user's computer. */
async function verify(app, dmg) {
  await capture('codesign', '--verify', '--deep', '--strict', app)
  // Without this file, updating from Signage 1.x would only quit the app.
  const relaunch = 'Contents/Frameworks/Squirrel.framework/Resources/ShipIt'
  await fs.access(join(app, relaunch), fs.constants.X_OK)
  await capture('spctl', '--assess', '--type', 'execute', app)
  await capture('xcrun', 'stapler', 'validate', app)
  const context = ['--context', 'context:primary-signature']
  await capture('spctl', '--assess', '--type', 'open', ...context, dmg)
  await capture('xcrun', 'stapler', 'validate', dmg)
}

/** Notarizes one app and packs its ZIP, updater archive and DMG. */
async function pack(app, version, commit, paths, credentials) {
  const { profile, identity, signerEnv } = credentials
  const work = await fs.mkdtemp(join(tmpdir(), 'signage-release-'))
  try {
    const upload = join(work, 'upload.zip')
    await capture('ditto', '-c', '-k', '--keepParent', app, upload)
    await notarize(upload, app, profile)

    await capture(
      'ditto',
      '-c',
      '-k',
      '--sequesterRsrc',
      '--keepParent',
      app,
      paths.zip,
    )
    // Without this flag, tar adds `._` files that break the signature.
    const tarFlags = ['--no-mac-metadata', '-czf', paths.archive]
    await capture('tar', ...tarFlags, '-C', dirname(app), basename(app))
    const signer = ['tauri', 'signer', 'sign', '--app-version', version]
    await run(signerEnv, 'pnpm', ...signer, paths.archive)

    await createDmg(app, paths.dmg, join(work, 'volume'))
    await retry('codesign', async () =>
      capture('codesign', '--sign', identity, '--timestamp', paths.dmg),
    )
    await notarize(paths.dmg, paths.dmg, profile)

    await verify(app, paths.dmg)
    await fs.writeFile(paths.commitFile, commit)
  } finally {
    await fs.rm(work, { recursive: true, force: true })
  }
}

/** Checks both archives with the key in the app, then writes both manifests. */
async function writeManifests(version, packages) {
  const releaseDate = new Date().toISOString()
  const configPath = join(ROOT, 'src-tauri/tauri.conf.json')
  const config = JSON.parse(await fs.readFile(configPath, 'utf8'))
  const publicKey = config.plugins.updater.pubkey

  // Installed copies must accept both archives.
  const archives = []
  for (const [arch, paths] of packages) {
    const archive = await fs.readFile(paths.archive)
    const signature = await fs.readFile(paths.signature, 'utf8')
    verifyUpdate({ archive, signature, publicKey, version })
    archives.push({ arch, name: basename(paths.archive), signature })
  }

  // Signage 1.x checks the hash and size of what it downloads.
  const files = []
  for (const path of [
    ...packages.map(([, { zip }]) => zip),
    ...packages.map(([, { dmg }]) => dmg),
  ]) {
    const content = await fs.readFile(path)
    const sha512 = createHash('sha512').update(content).digest('base64')
    files.push({ name: basename(path), sha512, size: content.length })
  }

  await fs.writeFile(
    LATEST_JSON,
    buildLatestJson({ version, releaseDate, archives }),
  )
  await fs.writeFile(
    LATEST_MAC_YML,
    buildLatestMacYml({ version, releaseDate, files }),
  )
}

const architectures = process.argv.slice(2)
if (!architectures.length || architectures.some((arch) => !(arch in TARGETS))) {
  throw new Error('Usage: node scripts/release-mac.mjs arm64 x64')
}

const commit = await readCommit()
const credentials = await preflight()
const { version } = JSON.parse(
  await fs.readFile(join(ROOT, 'package.json'), 'utf8'),
)
await fs.mkdir(DIST, { recursive: true })

// Files of an earlier run must not end up in this release.
const outdated = [
  LATEST_JSON,
  LATEST_MAC_YML,
  ...architectures.flatMap((arch) =>
    Object.values(releasePaths(arch, version)),
  ),
]
for (const path of outdated) await fs.rm(path, { force: true })

const errors = []
const apps = []
// One after the other, because Cargo locks its build directory. One failure
// does not stop the other architecture, so only the failed one needs a retry.
for (const arch of architectures) {
  try {
    apps.push([arch, await buildApp(arch, credentials.identity)])
  } catch (error) {
    errors.push(error)
  }
}
// Most of this is waiting for Apple, so both architectures run at once.
const results = await Promise.allSettled(
  apps.map(async ([arch, app]) =>
    pack(app, version, commit, releasePaths(arch, version), credentials),
  ),
)
errors.push(...results.flatMap(({ reason }) => reason ?? []))
if (errors.length) {
  throw new AggregateError(errors, `${errors.length} architecture(s) failed`)
}

/** Whether `dist/` has all files of one architecture from this commit. */
const isComplete = ([, { commitFile }]) =>
  existsSync(commitFile) && readFileSync(commitFile, 'utf8') === commit

const packages = Object.keys(TARGETS).map((arch) => [
  arch,
  releasePaths(arch, version),
])
const missing = packages.filter((entry) => !isComplete(entry))
// A manifest with one architecture would send Apple silicon users the Intel app.
if (missing.length) {
  const names = missing.map(([arch]) => arch).join(', ')
  console.log(
    `Not a release yet: the ${names} files of ${version} from commit ${commit} are missing.`,
  )
} else {
  await writeManifests(version, packages)
  console.log(`Signage ${version} is ready in dist/`)
}
