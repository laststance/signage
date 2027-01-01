# Signage

<br />
<p align="center">
    <img src="src-tauri/icons/icon.png" width="96" />
</p>

A macOS screensaver app with an interactive WebGL fluid. Built with Tauri 2, React, Vite, TypeScript, and TailwindCSS.

**Download**: [website](https://signage-pi.vercel.app) or [GitHub Releases](https://github.com/laststance/signage/releases/latest). Needs macOS 13 or later.

<br />

## Features

- 🌊 Default Mode - The pointer moves the fluid
- ⬛ Black Mirror Mode - A black screen
- ✨ Mental Reset Mode - A 10-minute break under slowly appearing stars. A click on the circle starts it, a gauge at the bottom shows how much of the 10 minutes has passed, it ends by itself, and Esc ends it at any time
- 💤 Open Mental Reset Mode when idle, optional - Shows its start screen after 5, 10, 15 or 30 minutes without input. It waits while a video, a call or another app keeps the display on. Choose a time shorter than the one after which macOS turns the display off
- ⌨️ Global shortcut - Shows and hides Signage from any app
- 🧭 Menu bar icon, hidden Dock icon and Start at Login, all optional
- 🔄 Automatic updates from GitHub Releases

<br />

## Prerequisites

- macOS with the Xcode Command Line Tools
- [Rust](https://rustup.rs) (stable)
- Node.js 26 and pnpm (versions in `package.json`)

<br />

## Installation

Clone the repository and install dependencies:

```bash
git clone https://github.com/laststance/signage
cd signage
pnpm install
```

<br />

## Development

Start the app with hot reload:

```bash
pnpm dev
```

Vite reloads the pages. Tauri rebuilds and restarts the app when Rust code changes.

Run the checks:

```bash
pnpm lint        # ESLint
pnpm typecheck   # TypeScript
pnpm test        # Page and release script tests
pnpm lint:rust   # rustfmt and Clippy (run `pnpm build:web` once before)
pnpm test:rust   # Rust tests
```

<br />

## Building for Production

```bash
# Unsigned app for local use
pnpm build:unpack

# Signed and notarized release files for Intel and Apple Silicon
APPLE_KEYCHAIN_PROFILE=signage-notarize pnpm build:mac
```

`build:unpack` writes `src-tauri/target/release/bundle/macos/Signage.app`. `build:mac` writes to `dist`. See the release procedure in [CLAUDE.md](CLAUDE.md).

<br />

## Commands and Events

The pages talk to the Rust core through typed functions in `app/lib/desktop.ts`:

```ts
import { changeShortcut, subscribe } from '@/app/lib/desktop'

// Call a command in src-tauri/src/commands.rs
const isSaved = await changeShortcut('CommandOrControl+Shift+S')

// Listen to an event from Rust. Returns a function that stops listening.
useEffect(() => subscribe('visual-mode-changed', setVisualMode), [])
```

To add a command: write it in `src-tauri/src/commands.rs`, list it in `src-tauri/src/main.rs`, and add a function to `app/lib/desktop.ts`.

<br />

## Titlebar Menu

Press the `Option (⌥)` key to show or hide the menu in the titlebar. Its items are in `lib/window/titlebarMenus.ts`. The native menus are in `src-tauri/src/menu.rs`.

<br />

## Contributing

Contributions are welcome! Feel free to submit a Pull Request.

<br />

## Project Structure

<!-- prettier-ignore-start -->
```markdown
├── app/                        # Pages (React)
│   ├── components/             # React components
│   ├── lib/desktop.ts          # Commands and events of the Rust core
│   ├── styles/                 # CSS and Tailwind files
│   ├── index.html              # Main window
│   └── settings.html           # Settings window
├── lib/window/                 # Titlebar
├── src-tauri/                  # Rust core
│   ├── src/                    # Windows, menus, shortcut, settings, updates
│   ├── bundle-files/           # Extra files inside Signage.app
│   ├── capabilities/           # What the pages may call
│   ├── icons/                  # App icon
│   └── tauri.conf.json         # Tauri configuration
├── scripts/                    # Release build
├── landing/                    # Website (Next.js)
└── vite.config.ts              # Vite and Vitest configuration
```
<!-- prettier-ignore-end -->
