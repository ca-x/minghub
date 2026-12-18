import { defineConfig } from 'vite'
import tailwindcss from '@tailwindcss/vite'

// Ship the toy images with the embedded console, including offline installs.
export default defineConfig({
  publicDir: 'node_modules/playcaptcha/assets',
  plugins: [tailwindcss()],
  build: {
    rollupOptions: {
      output: {
        manualChunks(id) {
          if (!id.includes('node_modules')) return
          if (id.includes('@cloudflare/kumo') || id.includes('@base-ui')) return 'vendor-kumo'
          if (id.includes('kubai-icons')) return 'vendor-icons'
          if (id.includes('@xterm')) return 'vendor-terminal'
          if (id.includes('qrcode.react') || id.includes('cherrystore-sdk')) return 'vendor-tools'
          if (id.includes('playcaptcha')) return 'vendor-captcha'
          if (id.includes('node_modules/react') || id.includes('node_modules/scheduler')) return 'vendor-react'
        },
      },
    },
  },
})
