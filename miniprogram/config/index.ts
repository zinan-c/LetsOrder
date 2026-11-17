import { defineConfig } from '@tarojs/cli'

export default defineConfig({
  projectName: 'letsorder',
  date: '2026-11-17',
  designWidth: 750,
  deviceRatio: { 750: 1 },
  sourceRoot: 'src',
  outputRoot: 'dist',
  framework: 'react',
  compiler: 'webpack5',
  plugins: [],
  mini: {},
  h5: {}
})
