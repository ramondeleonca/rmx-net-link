import react from '@vitejs/plugin-react'
import { defineConfig } from 'vite'
import { viteSingleFile } from 'vite-plugin-singlefile'

// One file, because the Station carries the Panel inside its own program.
export default defineConfig({ plugins: [react(), viteSingleFile()] })
