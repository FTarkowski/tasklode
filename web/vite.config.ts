import react from '@vitejs/plugin-react'
import { defineConfig } from 'vite'
import { demoSeed } from './src/demoSeed.ts'

const api = 'http://127.0.0.1:4280'

// https://vite.dev/config/
export default defineConfig(({ mode }) => ({
  ...(mode === 'demo' && {
    base: './',
    build: { outDir: 'dist-demo' },
    define: { __TASKLODE_DEMO_SEED__: JSON.stringify(demoSeed()) },
  }),
  plugins: [react()],
  server: {
    proxy: {
      '/api': {
        target: api,
        // The server accepts only its own Host, and changes only from its own Origin.
        changeOrigin: true,
        configure: (proxy) => {
          proxy.on('proxyReq', (proxyReq, req) => {
            const origin = req.headers.origin
            const host = req.headers.host
            // Rewrite only the dev page's own Origin; other sites stay refused.
            if (origin && host && origin === `http://${host}`) proxyReq.setHeader('origin', api)
          })
        },
      },
    },
  },
}))
