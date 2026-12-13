/** Route map shared by the menu bar, footer, search index and sitemap-facing pages. */
export const FEATURE_LINKS = [
  { key: 'menubar', href: '/features/macos-menu-bar-windows', icon: 'panel-top' },
  { key: 'island', href: '/features/dynamic-island-windows', icon: 'pill' },
  { key: 'control', href: '/#control-center', icon: 'sliders-horizontal' },
  { key: 'widgets', href: '/features/desktop-widgets-windows', icon: 'layout-grid' },
  { key: 'dock', href: '/features/dock-windows-11', icon: 'panel-bottom' },
  { key: 'search', href: '/#search', icon: 'search' },
] as const;

export const GUIDE_LINKS = [
  { key: 'install', href: '/guide#install', icon: 'download' },
  { key: 'settings', href: '/guide#settings', icon: 'settings-2' },
  { key: 'shortcuts', href: '/guide#shortcuts', icon: 'keyboard' },
  { key: 'faq', href: '/guide#faq', icon: 'circle-help' },
] as const;

export const PAGES = {
  home: '/',
  features: '/features',
  download: '/download',
  guide: '/guide',
  changelog: '/changelog',
  privacy: '/privacy',
  themes: '/themes',
} as const;
