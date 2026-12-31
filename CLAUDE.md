# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## Project Overview

Signage is a Tauri 2 desktop application featuring an interactive WebGL fluid dynamics screensaver. The core is Rust. The pages use React 19, TypeScript, Vite, and TailwindCSS and run in the WebKit of macOS. It runs exclusively on macOS 13 and later.

Versions 1.x used Electron. Those installs still update themselves through every new release, see [Auto-Update System](#auto-update-system).

## Development Commands

```bash
# Development
pnpm dev           # Start the app with hot reload
pnpm typecheck     # Run TypeScript type checking
pnpm lint          # Lint code
pnpm lint:fix      # Lint and auto-fix code issues
pnpm format        # Format code with Prettier
pnpm test          # Test the pages (Vitest) and the release scripts (node --test)
pnpm lint:rust     # rustfmt and Clippy
pnpm test:rust     # Rust tests

# Building (macOS only)
APPLE_KEYCHAIN_PROFILE=signage-notarize pnpm build:mac         # Build signed & notarized (x64 and arm64)
APPLE_KEYCHAIN_PROFILE=signage-notarize pnpm build:mac:intel   # Build signed & notarized (Intel only)
APPLE_KEYCHAIN_PROFILE=signage-notarize pnpm build:mac:apple   # Build signed & notarized (Apple Silicon only)
pnpm build:unpack                                               # Build unsigned app
```

`lint:rust` and `test:rust` embed the built pages, so run `pnpm build:web` once before.

**Node Version**: 26.12.1 (managed by Volta)
**Package Manager**: pnpm
**Rust**: stable. Intel builds need `rustup target add x86_64-apple-darwin`.

## Architecture Overview

### Rust Core and Pages

1. **Rust core** ([src-tauri/src/](src-tauri/src/))
   - [main.rs](src-tauri/src/main.rs): start, plugins and the command list
   - [windows.rs](src-tauri/src/windows.rs): main window, Settings window, Dock icon
   - [menu.rs](src-tauri/src/menu.rs), [tray.rs](src-tauri/src/tray.rs): app menu and menu bar icon
   - [mental_reset.rs](src-tauri/src/mental_reset.rs), [window_frames.rs](src-tauri/src/window_frames.rs): Mental Reset Mode
   - [idle.rs](src-tauri/src/idle.rs): opens Mental Reset Mode when nobody uses the Mac
   - [shortcuts.rs](src-tauri/src/shortcuts.rs), [keyboard_layout.rs](src-tauri/src/keyboard_layout.rs): global shortcut and the letter printed on its key
   - [settings.rs](src-tauri/src/settings.rs): `settings.json`, with the import from 1.x
   - [login_item.rs](src-tauri/src/login_item.rs): Start at Login
   - [updater.rs](src-tauri/src/updater.rs): automatic updates
   - [commands.rs](src-tauri/src/commands.rs), [events.rs](src-tauri/src/events.rs): what the pages call and receive

2. **Pages** ([app/renderer.tsx](app/renderer.tsx), [app/settings-renderer.tsx](app/settings-renderer.tsx))
   - Run the React application in WebKit
   - No access to files or the OS; they call the Rust core

### IPC Communication Pattern

[app/lib/desktop.ts](app/lib/desktop.ts) is the only file that calls Tauri. It has one typed function per command and `subscribe` for events:

```typescript
// Page → Rust, with an answer
const isSaved = await changeShortcut('F6')

// Rust → page. Returns a function that stops listening.
useEffect(() => subscribe('visual-mode-changed', setVisualMode), [])
```

Commands are in [src-tauri/src/commands.rs](src-tauri/src/commands.rs) and listed in `main.rs`. [src-tauri/capabilities/default.json](src-tauri/capabilities/default.json) lists the Tauri APIs the pages may use.

### Visual Mode System

A key architectural feature is the visual mode toggle:

- **Default Mode**: User-controlled interaction (mouse/touch)
- **Black Mirror Mode**: Black screen
- **Mental Reset Mode**: 10-minute break that ends by itself, see [Mental Reset Mode](#mental-reset-mode)

**Flow**:

1. Selection in the app menu or the menu bar menu ([src-tauri/src/menu.rs](src-tauri/src/menu.rs))
2. `visual_mode::set` stores the mode, checks the item in both menus and sends `visual-mode-changed` to the main window
3. [app/components/ui/use-visual-mode.ts](app/components/ui/use-visual-mode.ts) listens, and asks for the current mode after a reload
4. [app/components/App.tsx](app/components/App.tsx) shows `MentalReset` in Mental Reset Mode and `SplashCursor` in the other two, and [app/components/ui/splash-cursor.tsx](app/components/ui/splash-cursor.tsx) adjusts its behavior

### Mental Reset Mode

The menu item opens a start screen. The 10 minutes start with a click on its circle (`begin_mental_reset`). Rust owns the clock, Esc and the end ([src-tauri/src/mental_reset.rs](src-tauri/src/mental_reset.rs)). The page only draws, so Esc and the end work even if the page fails.

- [app/components/ui/mental-reset-timeline.ts](app/components/ui/mental-reset-timeline.ts) says what shows at each second. It has no clock, so its tests are plain function calls.
- At the end, the lines between the stars become the frames of the windows behind Signage. [src-tauri/src/window_frames.rs](src-tauri/src/window_frames.rs) reads only their position, size, layer, opacity and process ID. Never read the titles: they need the Screen Recording permission.
- `set_simple_fullscreen` takes the keyboard away from the page, so `Webview::set_focus` must follow each call.
- Debug builds start at a later second with `SIGNAGE_MENTAL_RESET_START=590`, so a check of the end does not take 10 minutes.
- With **Open Mental Reset Mode when idle** on, [src-tauri/src/idle.rs](src-tauri/src/idle.rs) opens the start screen. It never starts the 10 minutes, because nobody is there to watch. The idle time counts from the last input or the last busy moment: the mode is on, the screen is locked or off, an app keeps the display on, or the microphone is in use. Add only macOS calls that need no permission.
- Debug builds replace the minutes with `SIGNAGE_IDLE_SECONDS=20`. The setting must still be on.

### Dock Icon

With **Hide App Icon** on, the Dock icon shows only while a Signage window has focus, because macOS shows no app menu for an app without a Dock icon. `bring_to_front` in `windows.rs` brings the icon back before the window. In the other order, macOS keeps the menu of the other app.

## Path Aliases

Configured in [vite.config.ts](vite.config.ts) and [tsconfig.json](tsconfig.json):

- `@/app` → `./app` (pages)
- `@/lib` → `./lib` (titlebar)

## Build Configuration

### Vite

[vite.config.ts](vite.config.ts) builds `app/index.html` and `app/settings.html` into `out/`. The target is Safari 16, the WebKit of macOS 13. Vitest uses the same file.

### Tauri

[src-tauri/tauri.conf.json](src-tauri/tauri.conf.json) has the app identity, CSP, bundle and updater settings. The version comes from `package.json`.

Do not change `identifier`, `productName`, the signing Team or `plugins.updater.pubkey`. Installed copies refuse an update when one of them differs.

### Extra Bundle Files

[src-tauri/bundle-files/](src-tauri/bundle-files/) puts a `ShipIt` script into `Signage.app`. The updater of 1.x starts it to reopen the app after the update. `Contents/Frameworks/Squirrel.framework` is a link to it.

## Key Components

### SplashCursor (WebGL Fluid Simulation)

[app/components/ui/splash-cursor.tsx](app/components/ui/splash-cursor.tsx) is a complex WebGL-based fluid dynamics system:

- Implements Navier-Stokes equations for fluid simulation
- Uses multiple shader programs (splat, advection, divergence, pressure, etc.)
- Gets the mode from `useVisualMode`

### Custom Window System

[lib/window/](lib/window/) directory contains:

- **[titlebarMenus.ts](lib/window/titlebarMenus.ts)**: Titlebar menu, shown with the Option (⌥) key
- **[components/Titlebar.tsx](lib/window/components/Titlebar.tsx)**: Custom titlebar UI
- The items use the same `Action` names as the native menus in `menu.rs`

### Auto-Update System

The application uses `tauri-plugin-updater` for automatic updates with a VS Code/Slack-style UX pattern.

**Components**:

- **[src-tauri/src/updater.rs](src-tauri/src/updater.rs)**: Update checks, download and installation
- **[app/components/ui/update-banner.tsx](app/components/ui/update-banner.tsx)**: Non-intrusive update notification banner

**Flow**:

1. App checks for updates on startup (5s delay) and every 4 hours
2. Updates download silently in background
3. User sees non-intrusive banner at window bottom when update is ready
4. User clicks "Restart" to install, or dismisses to continue working
5. Update auto-installs on next app quit, unless that needs an administrator password. Then it waits for **Restart**

**Security Configuration**:

- Updates are signed with the updater key, and `tauri.conf.json` has the public key
- `requireSignedVersion` - The signature names the version, so an old archive cannot pose as a new one
- Updates served from GitHub Releases

**Signage 1.x**: Electron installs read `latest-mac.yml` and a ZIP from the newest release and replace themselves with the Tauri app. So every release keeps both files.

**IPC Events**:

- `update-checking` - Update check started
- `update-available` - New version found
- `update-not-available` - Already up to date
- `update-progress` - Download progress (percent, speed, transferred, total)
- `update-downloaded` - Ready to install
- `update-error` - Error occurred

**Manual Check**: Help menu → "Check for Updates…"

## Styling & UI

- **TailwindCSS v4** with Vite plugin
- **shadcn/ui**: Component library ([components.json](components.json))
- **Lucide React**: Icon library
- **Framer Motion**: Animation library
- **Class Variance Authority**: Component variants

Styles located in [app/styles/](app/styles/):

- [tailwind.css](app/styles/tailwind.css): TailwindCSS directives
- [app.css](app/styles/app.css): Application-specific styles

## Security Considerations

- The pages can only call the commands in `commands.rs` and the APIs in `capabilities/default.json`
- The CSP in `tauri.conf.json` allows no remote scripts
- Updates install only with a valid signature for their version

## Release Procedure

When releasing a new version, follow these steps in order:

### Prerequisites

- [ ] All feature/fix commits completed and pushed
- [ ] TypeScript passes: `pnpm typecheck`
- [ ] Lint passes: `pnpm lint` and `pnpm lint:rust`
- [ ] Tests pass: `pnpm test` and `pnpm test:rust`
- [ ] Intel target installed: `rustup target add x86_64-apple-darwin`
- [ ] Working tree is clean: `git status`

### 1. Bump Version

Edit `package.json` and increment the version:

- **Patch**: Bug fixes (1.3.0 → 1.3.1)
- **Minor**: New features (1.3.0 → 1.4.0)
- **Major**: Breaking changes (1.3.0 → 2.0.0)

```bash
# Commit the version bump
git add package.json
git commit -m "chore: bump version to X.Y.Z"
git push origin main
```

### 2. Build Signed & Notarized DMG

```bash
# Build for both Intel and Apple Silicon (signed & notarized)
APPLE_KEYCHAIN_PROFILE=signage-notarize pnpm build:mac
```

The script needs the notarytool profile `signage-notarize`, the "Developer ID Application" identity, the updater key `~/.tauri/signage.key` and its password in the login keychain (service `signage-updater-key`). Installed copies accept updates signed with this key only, so keep a backup of both.

**Note**: If one architecture fails, run its command again. The other one's files stay in `dist/`, and the manifests appear once both are complete and come from the same commit:

```bash
# Apple Silicon only
APPLE_KEYCHAIN_PROFILE=signage-notarize pnpm build:mac:apple

# Intel only
APPLE_KEYCHAIN_PROFILE=signage-notarize pnpm build:mac:intel
```

Build outputs in `dist/`:

| File                                    | Description                            |
| --------------------------------------- | -------------------------------------- |
| `signage-X.Y.Z-arm64.dmg`               | Apple Silicon DMG                      |
| `signage-X.Y.Z-x64.dmg`                 | Intel DMG                              |
| `Signage-X.Y.Z-arm64.app.tar.gz` (.sig) | Apple Silicon update for Signage 2.x   |
| `Signage-X.Y.Z-x64.app.tar.gz` (.sig)   | Intel update for Signage 2.x           |
| `latest.json`                           | **Update manifest for 2.x (REQUIRED)** |
| `Signage-X.Y.Z-arm64-mac.zip`           | Apple Silicon update for Signage 1.x   |
| `Signage-X.Y.Z-mac.zip`                 | Intel update for Signage 1.x           |
| `latest-mac.yml`                        | **Update manifest for 1.x (REQUIRED)** |

### 3. Create GitHub Release

```bash
gh release create vX.Y.Z \
  --title "vX.Y.Z" \
  --notes "$(cat <<'EOF'
## What's New in vX.Y.Z

### New Features / Bug Fixes
- Description of changes

### Downloads
- **Apple Silicon (M1/M2/M3/M4)**: signage-X.Y.Z-arm64.dmg
- **Intel Macs**: signage-X.Y.Z-x64.dmg
EOF
)" \
  dist/signage-X.Y.Z-arm64.dmg \
  dist/signage-X.Y.Z-x64.dmg \
  dist/Signage-X.Y.Z-arm64.app.tar.gz \
  dist/Signage-X.Y.Z-x64.app.tar.gz \
  dist/latest.json \
  dist/Signage-X.Y.Z-arm64-mac.zip \
  dist/Signage-X.Y.Z-mac.zip \
  dist/latest-mac.yml
```

**IMPORTANT**: Every release needs `latest.json` and `latest-mac.yml`. Signage 2.x reads the first one. Signage 1.x (Electron) reads the second one from the newest release, whatever version that is. Without them, auto-update fails with a 404 error.

### 4. Update Landing Page Download Links

Edit [landing/app/page.tsx](landing/app/page.tsx) lines ~131 and ~153:

```tsx
// Apple Silicon link (~line 131)
href =
  'https://github.com/laststance/signage/releases/download/vX.Y.Z/signage-X.Y.Z-arm64.dmg'

// Intel link (~line 153)
href =
  'https://github.com/laststance/signage/releases/download/vX.Y.Z/signage-X.Y.Z-x64.dmg'
```

### 5. Commit and Push Landing Page

```bash
git add landing/app/page.tsx
git commit -m "docs: update download links to vX.Y.Z"
git push origin main
```

Landing page auto-deploys via Vercel on push to main branch.

### Post-Release Verification

- [ ] GitHub Release page shows all 8 assets (2 DMGs, 2 `.app.tar.gz`, 2 ZIPs, `latest.json`, `latest-mac.yml`)
- [ ] Landing page links download correct version
- [ ] DMG installs and runs correctly on Apple Silicon
- [ ] DMG installs and runs correctly on Intel Mac
- [ ] Auto-update works: existing installation detects new version
- [ ] Update banner appears and "Restart" button functions correctly
