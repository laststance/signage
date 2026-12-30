/**
 * Builds the two files that tell installed apps about a new version.
 *
 * `scripts/release-mac.mjs` writes both into `dist/`. Every release needs both:
 * Signage 2.x reads `latest.json`, Signage 1.x (Electron) reads
 * `latest-mac.yml` from the newest release, whatever version that is.
 */

const RELEASES = 'https://github.com/laststance/signage/releases/download'

/**
 * macOS 13, as the Darwin version that `electron-updater` compares.
 *
 * Signage 1.4.6 and older run on macOS 12, which cannot open Signage 2.x.
 */
const MINIMUM_DARWIN_VERSION = '22.0.0'

/** Names the Tauri updater uses for each architecture. */
const TAURI_TARGETS = { arm64: 'darwin-aarch64', x64: 'darwin-x86_64' }

/**
 * Builds `latest.json` for the Tauri updater.
 *
 * @param {object} release
 * @param {string} release.version - Version without `v`.
 * @param {string} release.releaseDate - ISO 8601 date.
 * @param {{ arch: 'arm64' | 'x64', name: string, signature: string }[]} release.archives
 *   - `.app.tar.gz` files with the text of their `.sig` files.
 * @returns {string} JSON text.
 */
export function buildLatestJson({ version, releaseDate, archives }) {
  const platforms = Object.fromEntries(
    archives.map(({ arch, name, signature }) => [
      TAURI_TARGETS[arch],
      { signature, url: `${RELEASES}/v${version}/${name}` },
    ]),
  )
  return `${JSON.stringify({ version, pub_date: releaseDate, platforms }, null, 2)}\n`
}

/**
 * Builds `latest-mac.yml` for `electron-updater` in Signage 1.x.
 *
 * That updater takes the ZIP with `arm64` in its name on Apple silicon and the
 * other ZIP on Intel.
 *
 * @param {object} release
 * @param {string} release.version - Version without `v`.
 * @param {string} release.releaseDate - ISO 8601 date.
 * @param {{ name: string, sha512: string, size: number }[]} release.files
 *   - ZIP and DMG files, with Base64 hashes.
 * @returns {string} YAML text.
 * @throws When a ZIP file is missing. Without the Intel one, no Intel Mac could
 *   update. Without the arm64 one, Apple silicon Macs would get the Intel app.
 */
export function buildLatestMacYml({ version, releaseDate, files }) {
  const zips = files.filter(({ name }) => name.endsWith('.zip'))
  const intelZip = zips.find(({ name }) => !name.includes('arm64'))
  if (!intelZip || zips.length !== 2) {
    throw new Error('latest-mac.yml needs one ZIP file per architecture')
  }

  return [
    `version: ${version}`,
    'files:',
    ...files.flatMap(({ name, sha512, size }) => [
      `  - url: ${name}`,
      `    sha512: ${sha512}`,
      `    size: ${size}`,
    ]),
    // Old updaters read these two only, and expect the Intel app.
    `path: ${intelZip.name}`,
    `sha512: ${intelZip.sha512}`,
    `minimumSystemVersion: ${MINIMUM_DARWIN_VERSION}`,
    `releaseDate: '${releaseDate}'`,
    '',
  ].join('\n')
}
