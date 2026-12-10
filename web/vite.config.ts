import react from '@vitejs/plugin-react'
import { defineConfig } from 'vite'

// https://vite.dev/config/
export default defineConfig({
  plugins: [react()],
  server: {
    proxy: {
      // changeOrigin: the server accepts only its own Host header.
      '/api': { target: 'http://127.0.0.1:4280', changeOrigin: true },
    },
  },
})
