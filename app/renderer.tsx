import React from 'react'
import ReactDOM from 'react-dom/client'

import { WindowContextProvider, menuItems } from '@/lib/window'

import App from './components/App'
import { blockContextMenu } from './lib/blockContextMenu'
import '@/lib/window/window.css'

blockContextMenu()

ReactDOM.createRoot(document.getElementById('app') as HTMLElement).render(
  <React.StrictMode>
    <WindowContextProvider titlebar={{ title: '', menuItems }}>
      <App />
    </WindowContextProvider>
  </React.StrictMode>,
)
