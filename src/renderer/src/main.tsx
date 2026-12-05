import React from 'react'
import ReactDOM from 'react-dom/client'
import App from './App'
import { TrayPanel } from './components/TrayPanel'
import { CleanScreenOverlay } from './components/CleanScreenOverlay'
import { installSweepApi } from './lib/sweepApi'
import './styles.css'

installSweepApi()

const params = new URLSearchParams(window.location.search)
const route = params.get('route') || window.location.hash.replace(/^#\/?/, '') || 'main'
document.body.dataset.route = route || 'main'
if (route === 'tray') document.body.classList.add('route-tray')
if (route === 'cleanscreen') document.body.classList.add('route-cleanscreen')

const root = ReactDOM.createRoot(document.getElementById('root') as HTMLElement)

if (route === 'tray') {
  root.render(
    <React.StrictMode>
      <TrayPanel />
    </React.StrictMode>
  )
} else if (route === 'cleanscreen') {
  root.render(<CleanScreenOverlay />)
} else {
  root.render(
    <React.StrictMode>
      <App />
    </React.StrictMode>
  )
}
