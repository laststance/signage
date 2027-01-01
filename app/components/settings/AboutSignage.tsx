import { ArrowUpRight } from 'lucide-react'
import { useEffect, useState } from 'react'

import { Button } from '@/app/components/ui/button'
import { Card } from '@/app/components/ui/card'
import {
  checkForUpdates,
  getUpdateStatus,
  installUpdate,
  runAction,
  subscribe,
  type UpdateStatus,
} from '@/app/lib/desktop'

import { version } from '../../../package.json'
import icon from '../../../src-tauri/icons/icon.png'

function describe(status: UpdateStatus): string {
  switch (status.state) {
    case 'idle':
      return 'Signage automatically checks for and downloads updates.'
    case 'checking':
      return 'Checking for updates…'
    case 'current':
      return 'Signage is up to date.'
    case 'available':
      return `Signage ${status.version} is available.`
    case 'downloading':
      return status.percent === null
        ? 'Downloading update…'
        : `Downloading update… ${Math.round(status.percent)}%`
    case 'ready':
      return `Signage ${status.version} is ready to install.`
    case 'error':
      return status.message
  }
}

export default function AboutSignage() {
  const [status, setStatus] = useState<UpdateStatus>({ state: 'idle' })
  const [installing, setInstalling] = useState(false)

  useEffect(() => {
    // A live event takes precedence over an older snapshot still in transit.
    let acceptSnapshot = true
    const stop = subscribe(
      'update-status',
      (next) => {
        acceptSnapshot = false
        setStatus(next)
      },
      () => {
        getUpdateStatus()
          .then((next) => {
            if (acceptSnapshot) setStatus(next)
          })
          .catch(console.error)
      },
    )
    return (): void => {
      acceptSnapshot = false
      stop()
    }
  }, [])

  const update = async (): Promise<void> => {
    try {
      if (status.state === 'ready') {
        setInstalling(true)
        await installUpdate()
      } else {
        await checkForUpdates(status.state === 'available')
      }
    } catch (error) {
      setStatus({ state: 'error', message: String(error) })
    } finally {
      setInstalling(false)
    }
  }

  const busy =
    installing || status.state === 'checking' || status.state === 'downloading'
  return (
    <main className="text-center">
      <img src={icon} alt="" className="mx-auto mt-1 size-24 rounded-[22%]" />
      <h1 className="mt-2 text-2xl font-semibold tracking-tight">Signage</h1>
      <p className="mt-1 text-sm text-muted-foreground">Version {version}</p>
      <p className="mt-5 text-sm">Created by Ryota Murakami</p>
      <button
        onClick={async () => runAction('open-website').catch(console.error)}
        className="mt-1 inline-flex items-center gap-1 text-sm text-blue-400 hover:underline"
      >
        Laststance.io <ArrowUpRight aria-hidden="true" className="size-3.5" />
      </button>
      <Card className="mt-5 items-center gap-3 px-5 py-4">
        <h2 className="font-semibold">Software Update</h2>
        <p
          role="status"
          className="max-w-full break-words text-sm text-muted-foreground"
        >
          {installing ? 'Installing update…' : describe(status)}
        </p>
        {status.state === 'downloading' ? (
          <progress
            aria-label="Download progress"
            className="w-56 accent-white"
            max={100}
            value={status.percent ?? undefined}
          />
        ) : (
          <Button
            onClick={update}
            disabled={busy}
            className="bg-white text-zinc-950 hover:bg-zinc-100"
          >
            {status.state === 'ready'
              ? 'Restart to Install'
              : status.state === 'available'
                ? 'Download Update'
                : status.state === 'error'
                  ? 'Try Again'
                  : 'Check for Updates'}
          </Button>
        )}
      </Card>
    </main>
  )
}
