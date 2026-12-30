import type { TitlebarAction } from '@/app/lib/desktop'

export interface TitlebarMenu {
  name: string
  items: TitlebarMenuItem[]
}

export interface TitlebarMenuItem {
  name: string
  /** Runs in the Rust core. */
  action?: TitlebarAction
  /** Runs in this page. */
  actionCallback?: () => void
  shortcut?: string
  items?: TitlebarMenuItem[]
}

/** Runs a browser edit command on the focused element of this page. */
const runEditCommand = (command: string) => (): void => {
  document.execCommand(command)
}

export const menuItems: TitlebarMenu[] = [
  {
    name: 'File',
    items: [
      {
        name: 'Exit',
        action: 'close',
      },
    ],
  },
  {
    name: 'Edit',
    items: [
      {
        name: 'Undo',
        actionCallback: runEditCommand('undo'),
        shortcut: 'Ctrl+Z',
      },
      {
        name: 'Redo',
        actionCallback: runEditCommand('redo'),
        shortcut: 'Ctrl+Y',
      },
      {
        name: '---',
      },
      {
        name: 'Cut',
        actionCallback: runEditCommand('cut'),
        shortcut: 'Ctrl+X',
      },
      {
        name: 'Copy',
        actionCallback: runEditCommand('copy'),
        shortcut: 'Ctrl+C',
      },
      {
        name: 'Paste',
        actionCallback: runEditCommand('paste'),
        shortcut: 'Ctrl+V',
      },
      {
        name: 'Delete',
        actionCallback: runEditCommand('delete'),
      },
      {
        name: '---',
      },
      {
        name: 'Select All',
        actionCallback: runEditCommand('selectAll'),
        shortcut: 'Ctrl+A',
      },
    ],
  },
  {
    name: 'View',
    items: [
      {
        name: 'Reload',
        action: 'reload',
        shortcut: 'Ctrl+R',
      },
      {
        name: 'Force Reload',
        action: 'force-reload',
        shortcut: 'Ctrl+Shift+R',
      },
      // Release builds have no developer tools.
      ...(import.meta.env.DEV
        ? [
            {
              name: 'Toggle Developer Tools',
              action: 'toggle-dev-tools' as const,
              shortcut: 'Ctrl+Shift+I',
            },
          ]
        : []),
      {
        name: '---',
      },
      {
        name: 'Actual Size',
        action: 'actual-size',
        shortcut: 'Ctrl+0',
      },
      {
        name: 'Zoom In',
        action: 'zoom-in',
        shortcut: 'Ctrl++',
      },
      {
        name: 'Zoom Out',
        action: 'zoom-out',
        shortcut: 'Ctrl+-',
      },
      {
        name: '---',
      },
      {
        name: 'Toggle Fullscreen',
        action: 'toggle-fullscreen',
        shortcut: 'F11',
      },
    ],
  },
  {
    name: 'Window',
    items: [
      {
        name: 'Dark Mode',
        shortcut: 'Toggle',
        actionCallback: (): void => {
          document.documentElement.classList.toggle('light')
        },
      },
      {
        name: '---',
      },
      {
        name: 'Maximize',
        action: 'toggle-maximize',
        shortcut: 'Toggle',
      },
      {
        name: 'Minimize',
        action: 'minimize',
        shortcut: 'Ctrl+M',
      },
      {
        name: 'Close',
        action: 'close',
        shortcut: 'Ctrl+W',
      },
    ],
  },
  {
    name: 'Credits',
    items: [
      {
        name: 'Laststance.io',
        action: 'open-website',
        shortcut: '@laststance.io',
      },
    ],
  },
]
