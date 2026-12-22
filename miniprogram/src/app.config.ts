export default defineAppConfig({
  pages: ['pages/index/index', 'pages/login/index', 'pages/join/index', 'pages/gathering/index', 'pages/settings/index'],
  subPackages: [
    { root: 'packages/admin', pages: ['index', 'create'] },
    { root: 'packages/review', pages: ['index'] }
  ],
  window: { navigationBarTitleText: 'LetsOrder', navigationBarBackgroundColor: '#fff8ef', navigationBarTextStyle: 'black', enablePullDownRefresh: true },
  style: 'v2'
})
