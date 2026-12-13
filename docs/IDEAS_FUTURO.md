# Glassbar: ideas a futuro

Lista ampliada tras revisar el proyecto (v0.11.0, 12-dic-2026). Solo incluye lo que **no existe todavía**.
Marcas: ★ = trae usuarios · esfuerzo **P** (días), **M** (1-2 semanas), **G** (más).

## Qué hay hoy (para no repetir)

Barra con menús de la app, isla con ~35 avisos y tarjeta (música, temporizador, Pomodoro, llamada, audio,
bandeja con ZIP/PNG/JPG/OCR, vistazo), cesta al agitar, centro de control, Wi-Fi, Bluetooth, tiempo,
calendario, bandeja del sistema, buscador (apps, archivos, ajustes, calculadora, unidades, emojis, color,
portapapeles, atajos web, comandos, ajuste de ventanas por texto), 14 widgets con tamaños y diseños,
perfiles de widgets, doble escritorio, Dock (anclas, vistas previas, soltar archivos, 3 bordes), perfiles y
temas, cuentagotas, nota rápida, cafeína, brillo automático, asistentes de IA, varias pantallas, instalador
propio y actualizador.

## Lo que el análisis deja ver

1. **El cuello de botella es la distribución, no las funciones.** 52.000 líneas y 14 widgets, pero 3
   estrellas. Casi todo lo que más rinde está en las secciones 12 y 13.
2. **La portada del README se había quedado atrás** (corregido el 12-dic): la lista de funciones de arriba no
   mencionaba el Dock, los asistentes de IA, las varias pantallas ni el inglés; la guía de más abajo sí.
3. **Solo hay un atajo global** (Win+Alt+W). El buscador, la nota, el cuentagotas y la cafeína no tienen.
4. **Solo dos idiomas** y la tabla va compilada dentro del exe: nadie de fuera puede traducir.
5. **Nada es ampliable por terceros.** Ni widgets, ni elementos de barra, ni actividades de la isla, ni temas
   compartibles. Sin eso no hay comunidad que haga crecer el proyecto sola.

---

## 1. Barra de menús

1. ★ **Ocultar la barra automáticamente** y sacarla con el ratón arriba (el Dock ya lo hace). P
2. ★ **Elemento de script:** muestra la salida de un comando cada X segundos, con menú (estilo xbar/SwiftBar). M
3. **Velocidad de red** (subida/bajada) como elemento. P
4. **CPU, RAM y GPU** en miniatura (cifra o mini gráfico). P
5. **Temperatura** de CPU/GPU. M
6. **VPN:** estado y conexión rápida a las VPN de Windows. P
7. **Idioma del teclado** como elemento, con cambio al clic. P
8. **Indicador de escritorio virtual** con clic para cambiar y rueda para pasar. P
9. **Micrófono/cámara en uso** como punto fijo en la barra (hoy solo es un aviso en la isla). P
10. **Segundos** en el reloj y **segundo huso horario**. P
11. **Formato de fecha a medida** (patrón libre). P
12. **Altura de la barra** y tamaño de letra: compacta, normal, grande. M
13. **Zona de bandeja reordenable** con iconos «siempre ocultos» (estilo Bartender). M
14. **Separadores y espacios flexibles** entre elementos. P
15. **Barra flotante** (cápsula con márgenes y esquinas redondas) como estilo alternativo. M
16. **Color y opacidad del velo** de la barra a mano. P
17. **Semáforo de ventana** (cerrar, minimizar, maximizar) en la barra para la ventana maximizada. M
18. **Título de la ventana** junto al nombre de la app (opcional). P
19. **Clic central / doble clic en la barra** configurables (maximizar, escritorio, Mission Control). P
20. **Rueda sobre la barra:** volumen, brillo o cambiar de escritorio, a elegir. P
21. **Batería de auriculares/ratón Bluetooth** junto al icono cuando están conectados. P
22. **Luz nocturna y modo de energía** como elementos con menú. P
23. **Elemento «Ahora suena»** en texto para quien desactive la isla. P
24. **Menús de apps mejorados:** leer los menús reales por UI Automation en apps que los tienen (Office, VS Code…). G
25. **Arrastrar elementos con Ctrl** para reordenarlos en la propia barra, como en macOS. M

## 2. Isla y tarjeta

26. ★ **Notificaciones de Windows en la isla,** con respuesta rápida y botones. M
27. ★ **API local de actividades:** cualquier script publica progreso (`glassbar activity --title Build --progress 0.4`). M
28. **Dos actividades a la vez** (isla partida, como en iPhone). M
29. **Próximo evento** con cuenta atrás y botón «Unirse» (Teams/Meet/Zoom). M
30. **Progreso de copia de archivos** del Explorador. M
31. **Grabación y compartir pantalla** en curso (punto rojo y tiempo). P
32. **Impresión** en curso. P
33. **Letra sincronizada** de la canción (LRCLIB, sin clave). M
34. **«Me gusta» y añadir a lista** en YouTube Music/Spotify. M
35. **Cola y cambio de reproductor** cuando suenan dos fuentes. P
36. **Varios temporizadores** con nombre. P
37. **Cronómetro** con vueltas. P
38. **Alarmas** a una hora fija. P
39. **Enfoque/No molestar** con duración, y que la isla lo indique. P
40. **Estadísticas de Pomodoro** por semana, con exportación. P
41. **Actividad de CI:** último workflow de GitHub Actions del repo abierto (éxito, fallo, en curso). M
42. **Paquetes y vuelos:** seguimiento pegando un número. G
43. **Marcadores deportivos** en vivo del equipo elegido. M
44. **Reconocer la canción que suena** (estilo Shazam) con el audio del sistema. G
45. **Traducción rápida** del texto copiado, en la tarjeta. M
46. **Grabadora de voz** rápida desde la isla. M
47. **Posición de la isla:** centro, izquierda o derecha. P
48. **Isla sin barra:** solo la cápsula flotante, para quien quiera conservar la barra de Windows. M
49. **Colores y forma de la isla** (radio, borde, brillo) configurables. P
50. **Elegir qué avisos salen** uno a uno (hoy solo CPU y Bluetooth). P
51. **Historial de avisos** de la isla en la tarjeta. P
52. **Sonidos y vibración háptica** (touchpads de precisión) opcionales. P

## 3. Bandeja de archivos y cesta

53. **Portapapeles con elementos fijados** e imágenes, persistente y cifrado (hoy solo memoria). M
54. **Más acciones:** redimensionar imagen, quitar fondo, unir PDF, comprimir vídeo, calcular hash. M
55. **Subir y copiar enlace** (carpeta de OneDrive/Drive o servidor propio). M
56. **AirDrop local:** enviar a otro PC con Glassbar en la misma red. G
57. **Acciones a medida:** un script por tipo de archivo. P
58. **Fragmentos de texto** en la bandeja, con arrastre a cualquier app. P
59. **Vista rápida** (espacio) de lo que hay en la bandeja. M

## 4. Dock

60. ★ **Carpetas y pilas** (Descargas, Documentos) en abanico o rejilla. M
61. ★ **Progreso en el icono** (descargas, exportaciones: el dato de `ITaskbarList3`). M
62. **Efecto al minimizar** hacia el icono (escala o genio). M
63. **Separadores a mano** y espaciadores. P
64. **Dock en cada pantalla,** como la barra. M
65. **Tamaño libre** con deslizador y cambio arrastrando el separador, como en macOS. P
66. **Recientes:** sección de apps usadas hace poco. P
67. **Archivos y webs anclados,** no solo apps. P
68. **Listas de salto** de Windows (recientes de la app) en el menú del icono. M
69. **Cerrar, minimizar y mover de escritorio** desde la vista previa. P
70. **Clic central** en un icono: ventana nueva; **rueda**: pasar por sus ventanas. P
71. **Agrupar o no** las ventanas de una app. P
72. **Alineación:** centro, inicio o fin del borde. P
73. **Dock que se aparta** solo cuando una ventana lo toca (ocultación inteligente). P
74. **Packs de iconos** e icono a medida por app. M
75. **Lanzador de apps** tipo Launchpad desde un icono del Dock. M
76. **Widgets en el Dock:** reloj, tiempo o música como pieza del Dock. M
77. **Papelera con vista previa** y «deshacer último borrado». P
78. **Atajos Win+número** para las apps del Dock. P

## 5. Ventanas y escritorios

79. ★ **Ajuste de ventanas con atajos y zonas** (mitades, tercios, cuartos) con vista previa de cristal. Hoy solo se hace escribiendo en el buscador. M
80. ★ **Mission Control:** todas las ventanas a la vista, con los escritorios arriba. G
81. **Esquinas activas** configurables. P
82. **Alt+Tab propio** con el estilo de Glassbar. M
83. **Diseños guardados:** recolocar un conjunto de apps con un clic («trabajo», «directo»). M
84. **Recordar posición de ventanas por pantalla** al conectar o desconectar monitores. M
85. **Mover y redimensionar con Alt+arrastre** desde cualquier punto. M
86. **Ventana siempre encima** y **transparencia** desde el menú de la app. P
87. **Fondo distinto por escritorio virtual** y nombre del escritorio en la barra. P
88. **Stage Manager** sencillo: grupos de ventanas a un lado. G
89. **Esquinas redondeadas y sombra** para apps viejas que no las tienen. M

## 6. Buscador

90. ★ **Atajo global** para abrirlo (Alt+Espacio o Win+Espacio), configurable. P
91. **Vista previa** del resultado a la derecha (imagen, texto, PDF). M
92. **Búsqueda dentro de los archivos** y filtros (`tipo:pdf`, `hoy`). M
93. **Integración con Everything** si está instalado: resultados al instante. P
94. **Acciones sobre el resultado** (Tab): copiar ruta, abrir con, enviar a la bandeja. P
95. **Marcadores e historial del navegador.** M
96. **Pestañas abiertas del navegador** y ventanas abiertas («ir a…»). M
97. **Contactos, correos y eventos** (cuentas de Windows). M
98. **Conversión de moneda** y zonas horarias («15:00 madrid en tokio»). P
99. **Definiciones y traducción** al escribir. P
100. **Preguntar a la IA** con el asistente instalado (Claude, Codex, Ollama). M
101. **Fragmentos de texto** con palabra clave y expansión en cualquier app. M
102. **Procesos:** buscar y cerrar («kill chrome»). P
103. **Atajos propios:** palabra clave → comando, carpeta o URL definidos por el usuario. P
104. **Extensiones del buscador** por script (entrada → lista de resultados en JSON). M
105. **Aprender del uso:** subir lo que más se elige para cada texto. P

## 7. Widgets

106. ★ **Widgets de terceros** con un formato simple (manifiesto + datos JSON de un script o URL). G
107. ★ **Galería para añadir widgets** arrastrando, con vista previa. M
108. **Calendario con agenda real** (Google, Outlook, iCal por URL). M
109. **Notas adhesivas** en el escritorio. P
110. **Batería de todos los dispositivos** (PC, móvil, auriculares, ratón). P
111. **Hábitos** y racha diaria. P
112. **GitHub:** PRs, issues asignadas y estado de CI. M
113. **Domótica** (Home Assistant): luces y sensores. M
114. **Tiempo de pantalla** por app. M
115. **Red:** dispositivos, IP, prueba de velocidad. P
116. **Calidad del aire, UV y lluvia al minuto.** P
117. **Deportes, cripto con alertas, tipo de cambio.** P
118. **Correo sin leer** y **RSS a medida**. M
119. **Marco de fotos** de una carpeta o de Google Fotos, con efecto Ken Burns. P
120. **Enlaces y carpetas:** rejilla de accesos al estilo iOS. P
121. **Reloj analógico, flip clock y frase del día.** P
122. **Pila inteligente:** varios widgets en un hueco, rota según la hora. M
123. **Widgets interactivos:** marcar tareas, pausar música (revisar cuáles ya lo son y completar). P
124. **Widgets por encima de las ventanas** al pulsar un atajo (capa tipo Dashboard). M
125. **Tareas conectadas** a Microsoft To Do, Todoist o un Markdown. M
126. **Alertas de bolsa** en la isla al cruzar un precio. P
127. **Lectura posterior** en Noticias y resumen con IA opcional. M
128. **Salvapantallas** con reloj, fotos y widgets. M
129. **Guías de alineación** al arrastrar y bloqueo de posición. P

## 8. Centro de control y sistema

130. **Volumen por aplicación** y salida de audio por app. M
131. **Modo de energía, luz nocturna, ahorro de batería, modo avión, punto de acceso.** P
132. **Proyectar y pantalla inalámbrica.** P
133. **Brillo de monitores externos** (DDC/CI). M
134. **Grabación de pantalla** con GIF y recorte. G
135. **Captura con anotación** (flechas, desenfoque, texto) y fijarla en pantalla. M
136. **Módulos reordenables** en el centro de control. M
137. **Modos de enfoque** que cambian perfil, Dock, widgets y silencio. M
138. **Automatizaciones:** «al conectar X / a tal hora / al abrir Y, haz Z». G
139. **Salud de batería:** ciclos, desgaste, aviso al 80 %. P
140. **Limpieza:** temporales, descargas viejas, apps que arrancan con Windows. M
141. **Atajos globales configurables** para todas las herramientas. P
142. **Hoja de atajos:** mantener Win muestra los atajos de la app activa. M

## 9. Móvil

143. **Responder notificaciones** del móvil desde la isla. M
144. **Portapapeles compartido** PC ↔ móvil. G
145. **Controlar la música del móvil** y hacerlo sonar para encontrarlo. M
146. **Compatibilidad con KDE Connect** para quien no usa Enlace Móvil (y para iPhone). G
147. **Enviar archivo al móvil** arrastrándolo al widget. P

## 10. Asistentes de IA y desarrolladores

148. **Coste y tokens del día** por asistente y proyecto, con gráfico semanal. M
149. ★ **Aviso cuando un agente termina o pide permiso,** con clic para ir a su ventana. M
150. **Más asistentes:** Cursor, Copilot CLI, Aider, Ollama (modelo cargado y VRAM). P
151. **Sesiones activas** en la tarjeta: qué hace cada agente y en qué carpeta. M
152. **Puertos en escucha** (dev servers) con abrir y cerrar. P
153. **Contenedores Docker** y WSL: estado, arrancar, parar. M
154. **Rama y cambios sin commitear** del repo de la ventana activa. P
155. **CLI de Glassbar** (`glassbar timer 5m`, `glassbar notify`, `glassbar profile 2`). M
156. **Variables de entorno de prueba** documentadas para quien contribuya (ya existen varias). P

## 11. Personalización

157. ★ **Galería de temas** en la web con instalación por enlace `glassbar://`. M
158. **Editor de tema en vivo:** cristal (desenfoque, tinte, refracción), radios, sombra, tipografía. M
159. **Tema por hora** (amanecer/atardecer) y fondos dinámicos. P
160. **Acento desde el fondo de pantalla** automático. P
161. **Perfiles automáticos** por app, hora, batería o pantallas conectadas. M
162. **Exportar/importar toda la configuración** en un archivo y sincronizarla por carpeta en la nube. P
163. **Tipografía a elegir** (hoy fija). P
164. **Velocidad de las animaciones** y modo «sin animaciones» propio. P
165. **Sonidos de interfaz** opcionales. P
166. **Ajustes buscables** dentro de Configuración. P
167. **Restablecer cada sección** a sus valores de serie. P
168. **Modo simple:** solo barra e isla, todo lo demás apagado con un clic. P

## 12. Calidad, compatibilidad y confianza

169. ★ **Firma de código** para quitar el aviso de SmartScreen. P (cuesta dinero)
170. ★ **winget, Scoop y Chocolatey.** P
171. ★ **Microsoft Store** (MSIX). M
172. **ARM64** nativo. P
173. **Windows 10:** probar y documentar qué funciona. M
174. **Modo juego:** todo oculto y sin sondeos con un juego a pantalla completa. P
175. **Idiomas en archivos sueltos** para que la comunidad traduzca; empezar por pt, fr, de, zh, ja. M
176. **Accesibilidad:** nombres para lector de pantalla, alto contraste, todo por teclado. G
177. **Página de diagnóstico:** versión, pantallas, DPI, registros, botón «copiar para una issue». P
178. **Informe de fallos opcional** y anónimo. M
179. **Canal beta** en el actualizador y notas de la versión dentro de la app. P
180. **Copia de seguridad automática** de la configuración antes de actualizar. P
181. **Modo portátil** (configuración junto al exe). P
182. **Política de privacidad visible en la app:** qué conexiones hace y para qué. P
183. **Pruebas automáticas de imagen** de los paneles en CI (los renders ya existen). M
184. **Compilación reproducible en GitHub Actions** con el hash publicado. P

## 13. Crecimiento y comunidad

185. ★ **Rehacer el README:** GIF arriba, Dock, IA, varias pantallas, 14 widgets, inglés. P
186. ★ **Vídeo de 30 segundos** y GIFs de la isla y el Dock. P
187. ★ **Publicar en** r/Windows11, r/desktops, r/unixporn (Windows), Hacker News y Product Hunt. P
188. **Página «Vienes de macOS»** y comparativas (MyDockFinder, Droptop, YASB, Seelen UI). P
189. **Asistente de primer uso ampliado:** elegir estilo, Dock y barra de Windows en tres pasos. P
190. **«Qué hay de nuevo»** al actualizar, con dos o tres capturas. P
191. **Discussions o Discord** con canal para enseñar escritorios. P
192. **Hoja de ruta pública** con votos. P
193. **Guía para contribuir** y issues «good first issue». P
194. **Plantillas de issue** con el diagnóstico pegado. P
195. **Web en más idiomas** y páginas por función para SEO (ya hay 4). M
196. **Botón de compartir captura** del escritorio con marca discreta. P
197. **Patrocinios** (GitHub Sponsors) para pagar la firma de código. P
198. **Contar descargas por versión** (el dato ya lo da GitHub) y revisarlo en cada lanzamiento. P

---

## Orden propuesto

**Tanda 1: que lo prueben (2 semanas).** 185, 186, 170, 169, 190, 177.
**Tanda 2: lo que más piden quienes buscan «macOS en Windows».** 79, 90, 1, 141, 60, 61.
**Tanda 3: que se note cada día.** 26, 27, 149, 29, 130.
**Tanda 4: que lo amplíen otros.** 2, 104, 106, 157, 175.
**Después:** 80 (Mission Control), 138 (automatizaciones), 146 (KDE Connect).

## Estado (13-dic-2026)

**Hecho:** 1, 2, 3, 4, 26, 27, 29, 36, 37, 38, 60, 79, 80, 90, 98, 102, 104, 106, 107, 130, 138, 141, 149, 157, 170, 175, 177, 185, 190.

## Estado tras las tandas 7-15 (13-dic-2026, sin publicar)

**Hecho:**
- Barra: 6, 7, 8, 10, 11, 14, 18, 19, 20, 21, 22, 23.
- Isla: 31, 32, 33, 35, 39, 40, 41, 45, 47, 49, 50, 51.
- Dock y bandeja: 53, 57, 59, 63, 64, 65, 66, 67, 68, 71, 72, 73, 77, 78.
- Ventanas y buscador: 81, 83, 84, 85, 86, 89, 91, 92, 93, 94, 95, 96, 99, 100, 101, 103, 105.
- Widgets: 109, 110, 111, 112, 114, 115, 120, 121, 129; ya estaban 117 (cripto y divisas), 118 (RSS propio), 119 y 123.
- Sistema: 131, 132, 133, 139, 140.
- IA y desarrolladores: 148, 150, 151, 152, 153, 154, 155, 156.
- Personalización: 160, 162, 166, 168.
- Calidad y comunidad: 174, 179, 180, 181, 182, 184, 188, 193, 194, 198.

**A medias:**
- 16: la sombra de la barra se regula, pero el color y la opacidad del velo no.
- 52: el sonido sí; la vibración háptica no, porque Windows no da una API para los touchpads.
- 54: reducir imagen, hash y comprimir vídeo, sí. Quitar fondo y unir PDF no: necesitan librerías que no están.
- 116: el índice UV sí. Calidad del aire y lluvia al minuto, no: otra consulta a Open-Meteo y sitio en la interfaz.
- 137: modo concentración y perfiles existen por separado; enlazarlos pide pasar estado al cambiar de perfil.
- 164: hay opción propia «Sin animaciones», pero no velocidad: cada muelle tiene sus constantes y habría que pasarlas a una escala común.
- 188: la página «Vienes de macOS» sí; las comparativas con MyDockFinder, Droptop, YASB y Seelen UI no, porque hay que probar esas apps antes de afirmar nada.
- 193: falta marcar issues como «good first issue» en GitHub, cosa que hay que hacer desde la web.

**Aplazado:**
- Dock:
  - 58: los fragmentos van por palabra clave en cualquier app (101), no arrastrándolos desde la bandeja.
  - 62: el efecto genio pide animar la ventana de otra app.
  - 69: mover una ventana de escritorio desde la vista previa no tiene API pública.
  - 70: el clic central y la rueda chocan con los gestos del Dock.
  - 75: el Launchpad es una pantalla nueva entera.
- Ventanas:
  - 82: un Alt+Tab propio pide un gancho de teclado global y un sustituto completo.
  - 87: el fondo por escritorio virtual depende de una interfaz COM no documentada que cambia entre versiones de Windows.
- Widgets:
  - 117 (deportes): no hay una API gratuita sin clave.
  - 118 (correo): IMAP u OAuth con credenciales.
  - 122: la pila pide varios widgets en un mismo hueco.
  - 124: la capa sobre las ventanas pide un atajo global y otro orden de ventanas.
  - 127: el resumen con IA pide proveedor y clave.
  - 128: el salvapantallas es un `.scr` aparte.
- Sistema:
  - 135: la captura anotada es un editor entero.
  - 136: los módulos del Centro de control están fijos en el código de dibujo.
  - 142: mantener Win choca con el menú Inicio, y no hay API para leer los atajos de una app.
- Personalización:
  - 158: un editor de tema en vivo es grande (M).
  - 159: el tema por hora tocaría el modo claro u oscuro de Windows.
  - 163: la tipografía va fija en cada formato de texto.
  - 165: los sonidos de interfaz piden sonidos propios y van contra el diseño mínimo.
  - 167: las claves de `config.ini` no están agrupadas por sección.
- Calidad y comunidad:
  - 183: las pruebas de imagen en CI piden Direct2D en el runner.
  - 189: el asistente de primer uso por pasos es una pantalla nueva.
  - 195: la web vive en `web/` y se publica aparte.
  - 196: compartir captura con marca.

**Sin probar en real** (tocarían el ratón, las ventanas o las pantallas del usuario, o falta el programa):
- Alt+arrastre, diseños de ventanas, esquinas activas, Everything y la expansión de fragmentos.
- DDC con monitor externo y limpieza sobre el temporal de verdad.
- Docker.
- `glassbar timer/notify/profile` contra una barra en marcha.
- Arrastre bloqueado de widgets.
- Modo portátil fuera de las pruebas.
- El workflow de compilación, que nunca ha corrido en GitHub.

**Aplazado hasta tener el móvil conectado:** 146 (KDE Connect). Hace falta la app KDE Connect en el móvil
para emparejar y probar, y el enlace va cifrado con TLS: no hay crate de TLS en el proyecto (todo `--offline`),
así que tocaría hacerlo con SChannel de Windows (`Win32_Security_Authentication_Identity`) y un certificado
propio guardado en `%APPDATA%\glassbar`. Retomarlo cuando el usuario diga que tiene el móvil a mano.

## Plan del resto (13-dic-2026)

Una tanda por zona, un commit por ítem. Orden: lo pequeño y visible primero.

- **Tanda 7, barra:** 10, 11, 7, 8, 20, 19, 18, 16, 14, 23, 22, 6, 21.
- **Tanda 8, isla:** 47, 49, 50, 51, 39, 40, 31, 32, 35, 52, 41, 45, 33.
- **Tanda 9, Dock y bandeja:** 72, 70, 69, 63, 66, 67, 78, 71, 73, 65, 77, 64, 75, 68, 62, 58, 53, 57, 54, 59.
- **Tanda 10, ventanas y buscador:** 86, 81, 85, 83, 84, 82, 87, 89, 94, 103, 105, 102+, 93, 92, 99, 100, 95, 96, 91, 101.
- **Tanda 11, widgets:** 109, 120, 121, 111, 115, 116, 117, 110, 112, 119, 118, 129, 123, 122, 114, 124, 128, 127.
- **Tanda 12, sistema:** 131, 139, 132, 136, 137, 140, 133, 135, 142.
- **Tanda 13, IA y desarrolladores:** 152, 154, 150, 148, 151, 153, 155, 156.
- **Tanda 14, personalización:** 162, 166, 167, 168, 164, 163, 159, 160, 165, 158.
- **Tanda 15, calidad y comunidad:** 174, 181, 180, 182, 179, 193, 194, 184, 183, 188, 189, 196, 198, 195.

**Fuera de este plan** (necesitan algo que no está a mano): 146 KDE Connect y 143-145, 147 (el móvil);
169 firma de código y 197 patrocinios (dinero o cuenta); 171 Microsoft Store (cuenta de desarrollador);
186, 187, 191, 192 (vídeo, publicar en foros, Discord y hoja de ruta: los hace el usuario);
56 AirDrop local (dos PC); 173 Windows 10 y 172 ARM64 (sin equipo ni toolchain para probar);
178 informe de fallos (necesita servidor); 42, 43, 44 (paquetes, deportes y Shazam: APIs de pago o con clave);
97, 108, 113, 125 (cuentas del usuario: correo, Google/Outlook, Home Assistant, To Do); 61 (Windows no
deja leer el progreso de la barra de tareas de otras apps); 24, 88, 134, 176 (G: cada una pide su propio plan).
