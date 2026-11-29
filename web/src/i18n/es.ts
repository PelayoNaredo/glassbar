import type { DeepPartial } from './index';
import type { Dict } from './en';

/**
 * Spanish sample dictionary (disabled: `es` is not in ENABLED_LOCALES).
 * Any key left out falls back to English, so a translation can be shipped bit by bit.
 */
const es: DeepPartial<Dict> = {
  skip: 'Saltar al contenido',
  meta: {
    home: {
      title: 'Glassbar: barra de menús estilo macOS, Dynamic Island y Dock para Windows 11',
      description:
        'Barra superior estilo macOS para Windows 11, gratis y de código abierto, con Dynamic Island, Centro de control, widgets y Dock. Rust nativo, un solo .exe.',
    },
  },
  nav: {
    menuFeatures: 'Funciones',
    menuDownload: 'Descargar',
    menuGuide: 'Guía',
    menuChangelog: 'Novedades',
    search: 'Buscar',
    download: 'Descargar',
    language: 'Idioma',
  },
  hero: {
    title: 'Windows 11, con alma de Mac.',
    download: 'Descargar para Windows',
  },
  footer: {
    privacy: 'Privacidad: no recoge datos',
  },
};

export default es;
