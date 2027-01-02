import { ArrowUpRight, CircleCheck, RotateCw } from 'lucide-react'
import { useEffect, useState } from 'react'

import { Button } from '@/app/components/ui/button'
import {
  checkForUpdates,
  getUpdateStatus,
  installUpdate,
  runAction,
  subscribe,
  type UpdateStatus,
} from '@/app/lib/desktop'
import { cn } from '@/app/lib/utils'

import { version } from '../../../package.json'
import icon from '../../../src-tauri/icons/icon.png'

function UpdateSummary({ status }: { status: UpdateStatus }) {
  switch (status.state) {
    case 'idle':
      return null
    case 'checking':
      return (
        <>
          <RotateCw
            aria-hidden="true"
            className="size-3.5 motion-safe:animate-spin"
          />
          Checking…
        </>
      )
    case 'current':
      return (
        <>
          <CircleCheck aria-hidden="true" className="size-3.5" />
          Up to date
        </>
      )
    case 'available':
      return `${status.version} available`
    case 'downloading':
      return (
        <>
          Downloading
          <progress
            aria-label="Download progress"
            className="h-1 w-24 min-w-8 appearance-none overflow-hidden rounded-full accent-white motion-safe:indeterminate:animate-pulse [&::-webkit-progress-bar]:bg-zinc-700 [&::-webkit-progress-value]:bg-white"
            max={100}
            value={status.percent ?? undefined}
          />
          {status.percent !== null && `${Math.round(status.percent)}%`}
        </>
      )
    case 'ready':
      return `${status.version} ready`
    case 'error':
      return <span className="text-red-300">{status.message}</span>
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

  const canCheck = status.state === 'idle' || status.state === 'current'
  const action =
    status.state === 'available'
      ? 'Download Update'
      : status.state === 'ready'
        ? 'Restart to Install'
        : status.state === 'error'
          ? 'Try Again'
          : null
  return (
    <main className="text-center">
      <img src={icon} alt="" className="mx-auto mt-1 size-24 rounded-[22%]" />
      <h1 className="mt-2 text-2xl font-semibold tracking-tight">Signage</h1>
      <div className="mt-1 flex min-h-6 flex-wrap items-center justify-center gap-x-2.5 gap-y-1">
        <span className="shrink-0 text-sm text-muted-foreground">
          Version {version}
        </span>
        <span
          role="status"
          className={cn(
            'flex min-w-0 items-center justify-center gap-1.5 text-[13px] leading-5 text-zinc-400 [overflow-wrap:anywhere] empty:hidden',
            status.state !== 'error' &&
              'before:mr-1 before:h-3 before:w-px before:shrink-0 before:bg-zinc-700',
          )}
        >
          {installing ? 'Installing…' : <UpdateSummary status={status} />}
        </span>
        {canCheck && (
          <Button
            size="icon"
            variant="secondary"
            className="size-6 rounded-full bg-zinc-800 text-zinc-300 ring-1 ring-inset ring-white/5 hover:bg-zinc-700"
            aria-label="Check for Updates"
            title="Check for Updates"
            onClick={update}
          >
            <RotateCw aria-hidden="true" className="size-3.5" />
          </Button>
        )}
      </div>
      {!installing && action && (
        <Button
          onClick={update}
          size="sm"
          variant={status.state === 'error' ? 'secondary' : 'default'}
          className={cn(
            'mt-1.5 h-7 px-3 text-[13px]',
            status.state !== 'error' &&
              'bg-white text-zinc-950 hover:bg-zinc-100',
          )}
        >
          {action}
        </Button>
      )}
      <p className="mt-5 text-sm">Created by Ryota Murakami</p>
      <button
        onClick={async () => runAction('open-website').catch(console.error)}
        className="mt-1 inline-flex items-center gap-1 text-sm text-blue-400 hover:underline"
      >
        Laststance.io <ArrowUpRight aria-hidden="true" className="size-3.5" />
      </button>
    </main>
  )
}
