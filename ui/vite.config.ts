import { copyFileSync, readFileSync } from 'node:fs'
import { createHash } from 'node:crypto'
import { defineConfig } from 'vite'
import vue from '@vitejs/plugin-vue'
import { viteSingleFile } from 'vite-plugin-singlefile'

export default defineConfig({
  plugins: [{
    name: 'offline-mediapipe',
    buildStart() {
      const dir = 'public/mediapipe'
      const pkg = 'node_modules/@mediapipe/tasks-vision'
      const hash = createHash('sha256').update(readFileSync(dir + '/face_landmarker.task')).digest('hex')
      if (hash !== '64184e229b263107bc2b804c6625db1341ff2bb731874b0bcc2fe6544e0bc9ff')
        this.error('Unexpected Face Landmarker model checksum')
      const pose = createHash('sha256').update(readFileSync(dir + '/pose_landmarker_lite.task')).digest('hex')
      if (pose !== '59929e1d1ee95287735ddd833b19cf4ac46d29bc7afddbbf6753c459690d574a')
        this.error('Unexpected Pose Landmarker model checksum')
      const hand = createHash('sha256').update(readFileSync(dir + '/hand_landmarker.task')).digest('hex')
      if (hand !== 'fbc2a30080c3c557093b5ddfc334698132eb341044ccee322ccf8bcf3607cde1')
        this.error('Unexpected Hand Landmarker model checksum')
      for (const file of ['vision_wasm_module_internal.js', 'vision_wasm_module_internal.wasm'])
        copyFileSync(pkg + '/wasm/' + file, dir + '/' + file)
      for (const file of ['LICENSE', 'NOTICE'])
        copyFileSync(pkg + '/' + file, dir + '/' + file + '.txt')
    },
  }, vue(), viteSingleFile(), {
    name: 'normalize-html',
    enforce: 'post',
    generateBundle(_, bundle) {
      const page = bundle['index.html']
      if (page?.type === 'asset' && typeof page.source === 'string') {
        page.source = page.source.replace(/\r\n/g, '\n')
      }
    },
  }],
  worker: { format: 'es' },
  build: {
    target: 'es2020',
    outDir: 'dist',
    assetsInlineLimit: 100000000,
    cssCodeSplit: false,
  },
})
