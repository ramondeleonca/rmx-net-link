import { createRoot } from 'react-dom/client'
import { App } from './App'
import { start } from './station'
import './style.css'

// A long press is part of playing.
addEventListener('contextmenu', event => event.preventDefault())
start()
createRoot(document.getElementById('root')!).render(<App />)
