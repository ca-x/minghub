import { defineConfig } from 'vite'

// Ship the toy images with the embedded console, including offline installs.
export default defineConfig({ publicDir: 'node_modules/playcaptcha/assets' })
