# Lista de funciones: ArrowVortex vs Step Charter

Estado: ✅ hecho · 🟡 parcial · ❌ pendiente

La lista de ArrowVortex sale de los menús, diálogos, atajos y textos de ArrowVortex 1.0.1
(`D:\ArrowVortex-1.0.1-Windows`) y del código de la versión actual
([uvcat7/ArrowVortex](https://github.com/uvcat7/ArrowVortex), rama `beta`); lo que sólo
tiene la versión actual lo dice en las notas. Al final están los extras propios y las ideas
nuevas, y en la [sección 13](#13-hoja-de-ruta), la hoja de ruta de las próximas versiones.

**Resumen de paridad con ArrowVortex:** 106 ✅ · 6 🟡 · 16 ❌ (128 funciones)

---

## 1. Archivos

| Función | Estado | Notas |
|---|---|---|
| Abrir `.ssc` | ✅ | Incluye split timing y formato StepF2 |
| Abrir `.sm` | ✅ | Se guarda como `.ssc` |
| Abrir `.dwi` | ❌ | |
| Abrir `.osu` / `.osz` (osu!mania) | ❌ | |
| Abrir un audio suelto (`.ogg/.mp3/.wav`) para empezar un simfile nuevo | ✅ | Desde *Abrir*, arrastrándolo o *Archivo → Nuevo simfile desde audio*; crea el `.ssc` junto al audio |
| Guardar `.ssc` | ✅ | Sin pérdidas; `.bak` del original la primera vez |
| Guardar `.sm` | ❌ | |
| Guardar como | 🟡 | Sólo a `.ssc` |
| Archivos recientes | ✅ | Con *Limpiar lista* |
| Cerrar archivo | ✅ | |
| Simfile anterior / siguiente de la carpeta (Shift+F5/F6) | ❌ | |
| Convertir la música a `.ogg` (oggenc2) | ❌ | |
| Convertir la música a `.mp3` o `.wav` | ❌ | De la versión actual de ArrowVortex |
| Aviso de cambios sin guardar | ✅ | Al abrir otro, cerrar o salir |
| Arrastrar y soltar archivos | ✅ | |

## 2. Charts

| Función | Estado | Notas |
|---|---|---|
| Lista de charts | ✅ | Panel lateral, con *+ Nuevo*, ◀ ▶ (F5/F6), *Propiedades* y *Borrar* (en ArrowVortex es un diálogo, Shift+L, y un menú *Chart*) |
| Chart anterior / siguiente (F5/F6) | ✅ | |
| Nuevo chart | ✅ | Shift+N; copia los cambios de BPM del chart actual (y, si se marca, sus gimmicks) y puede copiar las notas (convertidas entre single, half-double y double) |
| Borrar chart | ✅ | Ctrl+Supr, con confirmación y deshacer |
| Propiedades del chart (tipo, descripción, dificultad, nivel, autor) | ✅ | Shift+C; el tipo sólo cambia entre estilos con el mismo número de columnas |
| Estadísticas del chart: conteo de notas (cada tipo las selecciona; copiar), NPS promedio y máximo y gráfico de densidad | ✅ | En *Propiedades del chart*, como ArrowVortex. Un salto cuenta como una pisada, y en pump un hold que empieza en el mismo panel a un beat o menos de otro hold no cuenta (el panel queda apretado); el máximo es el mismo del minimapa; el gráfico abarca toda la canción, con el cursor y la línea del BPM (si cambia), y un clic lleva el cursor ahí, igual que el máximo. El NPS y el gráfico son de la versión actual de ArrowVortex |
| Estimar la dificultad analizando las notas | ✅ | En *Propiedades del chart*, junto al nivel, con *Aplicar* (nunca lo cambia solo). Entrenado con los charts oficiales de pump (1st a Phoenix 2), single y double por separado; además de la densidad (lo único que usa ArrowVortex, entrenado con ITG) mira saltos, taps con un hold apretado, movimiento, cruces y giros (según la forma de pisar más cómoda), jacks y, en double, los cambios de pad. Estima en la escala de Phoenix (a igual chart pone más nivel que las versiones viejas): con los charts de Phoenix y Phoenix 2 acierta con ±1 en el 70 % de los singles y el 68 % de los doubles, y con ±2 en el 92 %. Cómo se calcula: [docs/estimador-nivel.png](docs/estimador-nivel.png) |
| Convertir ITG couples ↔ routine | ❌ | |

## 3. Propiedades de la canción

| Función | Estado | Notas |
|---|---|---|
| Ver título, artista, crédito, música, offset y BPM | ✅ | Panel lateral; el offset y el BPM inicial también se editan ahí |
| Editar título, subtítulo, artista, transliteraciones y crédito | ✅ | Shift+P; también el género |
| Editar rutas de música, banner, fondo y CD title | ✅ | Al cambiar la música o el fondo se recargan |
| Buscar audio e imágenes en la carpeta del simfile | ✅ | Lista de los archivos de la carpeta junto a cada campo |
| Display BPM | ✅ | Real, fijo, rango o aleatorio (`*`) |
| Preview de la música (inicio/duración, "desde la selección", reproducir) | ✅ | También "inicio en el cursor". Con *Propiedades de la canción* abierta, se marca en el notefield y en el minimapa (como el *SONG PREVIEW* de ArrowVortex, que también se ve sólo con esa ventana abierta) |

## 4. Estilos de juego

| Función | Estado | Notas |
|---|---|---|
| pump-single (5) | ✅ | |
| pump-halfdouble (6) | ✅ | |
| pump-double (10) | ✅ | |
| pump-couple (10) | ✅ | Marcado como estilo de StepMania 5 (en Pump, XSanity y StepF2 el co-op es Pump Co-op) |
| pump-routine (10, 2 jugadores) | ✅ | Marcado como estilo de StepMania 5 |
| Estilos dance (single, double, couple, routine, solo) | ✅ | Con noteskin vectorial |
| Estilos configurables (`settings/styles.txt`: pad, mirror, pies) | ❌ | Por ahora están fijos en el código |

## 5. Vista / notefield

| Función | Estado | Notas |
|---|---|---|
| Vista por tiempo (C-mod) | ✅ | |
| Vista por filas (X-mod) | ✅ | |
| Zoom | ✅ | |
| Escala de las notas | ✅ | 1 = tamaño normal (de 0,25 a 2); Ctrl + / Ctrl −, Ctrl+Alt+rueda o *Vista* |
| Restablecer el zoom | ✅ | *Vista → Restablecer el zoom y el tamaño de las notas*; también hay deslizadores en *Vista* (como el diálogo de zoom de ArrowVortex) |
| Reverse scroll | ✅ | |
| Posición de los receptores | 🟡 | Sólo la vertical |
| Líneas de beat y números de compás | ✅ | Respeta las time signatures |
| Diamantes del snap a los lados de los receptores | ✅ | Con la textura de ArrowVortex y el número del snap; 1/20 y los personalizados usan el diamante del snap personalizado |
| Opciones de las líneas de beat: snap actual, colores del snap y resaltar la fila del mouse | 🟡 | Las líneas del snap actual se ven siempre (tenues); faltan los colores y resaltar la fila del mouse. De la versión actual de ArrowVortex |
| Cajas de cambios de tempo | ✅ | Todos los tipos de segmento |
| Ayuda de tempo (tempo help) | ✅ | Al pasar el mouse por una caja: tipo, valor, beat y explicación |
| Waveform | ✅ | Uno solo al centro (ArrowVortex dibuja uno por canal): el canal izquierdo hacia la izquierda y el derecho hacia la derecha. Con el audio mismo al acercarse (no sólo picos). No se dibuja en la vista de juego |
| Ajustes del waveform (colores, estilo, luminancia, suavizado) | ✅ | *Vista → Ajustes del waveform*: presets *Vortex* y *DDReam* de ArrowVortex y el de Step Charter, colores de fondo, onda y filtro (con transparencia), luminancia uniforme o según la amplitud, forma rectificada o con signo y suavizado de 1× a 4×. Se guardan |
| Filtro de frecuencias del waveform (superpuesto) | ✅ | Pasa altos o pasa bajos (Butterworth de orden 3, la misma intensidad → frecuencia de corte de ArrowVortex, que se muestra en Hz), encima del original o solo. Se aplica al momento (sin botón *Apply filter*) y se calcula en segundo plano |
| Fondo de la canción (stretch / letterbox / crop, opacidad, ocultar) | 🟡 | Sólo crop, opacidad y ocultar |
| Noteskins intercambiables (Classic, metal, simple, pump, bar) | 🟡 | Pump de ArrowVortex integrado, vectorial y los noteskins pump importados del simulador; no lee el formato propio de ArrowVortex (Classic, metal, simple, bar) |
| Noteskin clásico por cuantización | ❌ | |
| Chart preview (vista como en el juego) | ✅ | Vista de juego (Shift+G): `#SCROLLS` y `#SPEEDS` como en StepMania 5; al reproducir, los stops congelan y los warps saltan |
| Notefield de vista previa al lado (C-mod, X-mod o variable con los speeds) | ❌ | La vista de juego reemplaza al notefield principal; no hay un segundo panel. De la versión actual de ArrowVortex |
| Minimapa (notas / densidad) | ✅ | Panel derecho a escala fija que se desplaza con el chart; click/arrastre para navegar, rueda por compás, Ctrl+rueda sobre el minimapa para su escala (Shift+M). La densidad, en notas por segundo reales, es la misma en todas las vistas |
| Barra de estado (chart, snap, BPM, fila, beat, compás, posición del mouse, tiempo, modo, scroll, speed) | ✅ | *Vista → Barra de estado* elige qué se ve; la posición del mouse (compás, beat y tiempo) aparece con el mouse sobre el notefield; speed y scroll, en la vista de juego. Posición del mouse, scroll y speed son de la versión actual de ArrowVortex |
| Brillo de receptores al pasar las notas | ✅ | También destellan en cada beat al reproducir |
| Notas en warps / fakes marcadas | ✅ | Se dibujan atenuadas |
| Mostrar / ocultar las notas | ✅ | *Vista → Mostrar notas* (se recuerda) |

## 6. Cursor y navegación

| Función | Estado | Notas |
|---|---|---|
| Mover el cursor según el snap (↑ ↓, rueda) | ✅ | |
| Beat / compás anterior y siguiente | ✅ | |
| Inicio / fin del chart | ✅ | El final es el mismo para el cursor, el minimapa y la reproducción: lo último entre nota, cambio de tempo y música, más 2 s (ArrowVortex redondea al compás siguiente) |
| Inicio / fin de un stream (Ctrl+↑ ↓) | ✅ | Stream = notas a la misma distancia; las de una misma fila (saltos, brackets) cuentan como una, así un salto no corta el stream |
| Inicio / fin de la selección | ✅ | Ctrl+Inicio / Ctrl+Fin |
| Cambiar el snap (← →) | ✅ | Sin snap, 1/4 … 1/192 y el personalizado; con 1/20 entre 1/16 y 1/24 (ArrowVortex no lo tiene: allí sería un snap personalizado) |
| Snap personalizado (p. ej. 20avos) y fijar/restablecer snap | ✅ | *Vista → Snap*: de 4 a 192 divisiones por compás, con las líneas en las filas redondeadas como en ArrowVortex; cuando hay uno, ← → lo alcanzan después de 1/192. *Restablecer* vuelve a 1/16 |
| Sin snap (el cursor se mueve fila por fila y la rueda, libre) | ✅ | Antes de 1/4 en el ciclo de ← →, como en ArrowVortex; sin diamantes y sin avanzar al poner una nota. En ArrowVortex *Restablecer* vuelve a sin snap; aquí vuelve a 1/16 |
| Click para mover el cursor | ✅ | Clic del medio, como en ArrowVortex (el izquierdo sólo selecciona) |
| Avanzar el cursor un snap al poner una nota (*jump to next note*, Shift+J) | ✅ | Opción en *Editar* que se guarda entre sesiones: con la música en pausa, al soltar las teclas de las notas el cursor baja un snap (una vez por salto, desde el final del hold) |

## 7. Edición de notas

| Función | Estado | Notas |
|---|---|---|
| Poner / quitar notas con el teclado | ✅ | Teclas 1–0, como ArrowVortex: la nota queda al soltar la tecla; sobre una nota, la quita; una nota en medio o al final de un hold lo recorta (medio beat antes) y un hold nuevo tapa lo que tiene adentro. Con la música sonando se ponen al instante, y un hold empezado en pausa sigue creciendo al reproducir hasta soltar la tecla |
| Holds manteniendo la tecla y moviendo el cursor | ✅ | Hacia abajo o hacia arriba; un hold que sube dentro de otro se une con él |
| Rolls y minas | ✅ | Shift / Alt + tecla (atajos propios) |
| Deshacer / rehacer | ✅ | Si las notas que cambian no se ven, el cursor va a esa fila (opción en *Editar*, activada; como en ArrowVortex, los cambios de tempo no lo mueven) |
| Seleccionar región (Tab), antes o después del cursor, todo | ✅ | También selección rectangular con el mouse y Shift+click |
| Seleccionar por tipo (pasos, minas, holds, rolls, fakes, lifts, saltos, notas en warp) | ✅ | Dentro de la región actual o en todo el chart (menú *Editar* y panel lateral) |
| Seleccionar por cuantización (4th … 192nd) | ✅ | |
| Copiar / cortar / pegar / borrar | ✅ | Pega en el cursor reemplazando la región; sirve entre ventanas; incluye las cajas de tempo seleccionadas |
| Pegar sin borrar lo que hay en la región (*Insert Paste*, Ctrl+Shift+V) | ✅ | *Editar → Pegar sin borrar*: suma lo pegado a las notas que ya están (los choques se resuelven como al poner notas con las teclas) y deja seleccionadas sólo las pegadas. De la versión actual de ArrowVortex |
| Copia basada en tiempo (time-based copy) | ❌ | |
| Notas → minas / fakes / lifts, y al revés | ✅ | *Editar → Convertir*; los tokens de StepF2 se actualizan y de fake a nota se conserva el hold |
| Holds → pasos / minas | ✅ | *Editar → Convertir* |
| Holds ↔ rolls | ✅ | Tecla º (bajo Esc, la misma que en ArrowVortex) |
| Cambiar el jugador de las notas (routine) | ✅ | `/` con selección pasa las notas al jugador siguiente; sin selección, cambia el de las notas nuevas |
| Espejo horizontal / vertical / completo | ✅ | Y / T / G, con los mapeos de `styles.txt` |
| Cambiar de lado (mitad izquierda ↔ derecha) | ✅ | De la versión actual de ArrowVortex; en double pasa las notas de un pad al otro sin espejarlas |
| Escalar notas (2:1, 3:2, 4:3, 1:2, 2:3, 3:4) | ✅ | *Editar → Escalar*, respecto a la primera nota; lo que sale de la región se elimina |
| Recuantizar: llevar las notas seleccionadas al snap actual sin desfasarlas | ✅ | *Editar → Recuantizar al snap* (Ctrl+R): las notas fuera del snap van a la línea más cercana y el BPM cambia alrededor (con scrolls que lo compensan) para que sigan sonando a tiempo. ArrowVortex además recolorea (con 1/16 también mueve negras y corcheas); aquí las que ya están en el snap no se tocan. De la versión actual de ArrowVortex |
| Insertar / borrar beats en el cursor | ✅ | Editor de tempo (Shift+T), en este chart o en todos; mueve notas y cambios de tempo |
| Exportar notas como tabla Lua | ❌ | |
| Copiar información de las notas al portapapeles | ❌ | |

## 8. Tempo y sincronía

| Función | Estado | Notas |
|---|---|---|
| Leer y respetar BPMs, stops, delays, warps (orden de StepMania 5) | ✅ | |
| Ver time signatures, tickcounts, combos, speeds, scrolls, fakes y labels | ✅ | |
| Timing propio por chart (split timing) | ✅ | Los gimmicks y cambios de tempo son siempre del chart: al editarlos en un chart que usa el de la canción, se le crea uno propio |
| Adjust Sync: ajustar offset y BPM inicial, mover el primer beat | ✅ | En el panel izquierdo; se aplica a la canción y a todos los charts (el BPM, a los que empezaban con el mismo) |
| Detección automática de BPM y offset | ✅ | *Tempo → Detectar BPM y offset…*, con el método de ArrowVortex (golpes con aubio *complex*): hasta 3 BPM con su porcentaje. Sin selección analiza toda la canción y cambia el BPM inicial y el offset (el más cercano al actual, para no correr las notas beats enteros); con selección, pone un cambio de BPM al inicio. Si el entero o el medio más cercano encaja casi igual, propone ése |
| Doble / mitad de BPM, offset ± medio beat / ± un beat | ✅ | También offset ±1 / ±10 ms |
| Adjust Tempo: insertar y editar BPM, stop, delay, warp | ✅ | Editor de tempo (Shift+T), con lista de segmentos |
| Adjust Tempo SM5: time sig., tickcount, combo, speed, scroll, fake, label | ✅ | Editor de tempo (Shift+T), sección *StepMania 5* |
| Insertar un cambio de BPM que encierre la selección (Ctrl+B) | ✅ | Mismo BPM en los extremos de la selección (o en el cursor): no altera la sincronía |
| Visual sync (arrastrar beats al audio; ancla en cursor o receptor) | ✅ | Mantener B (sin destruir: sólo entre las notas o cambios de tempo vecinos) o Alt+B (destructivo: cambia el BPM anterior) y mover el mouse, en la vista por tiempo; en el beat 0 mueve el offset. *Tempo → Ancla del visual sync*: la fila del mouse (por defecto, como ArrowVortex) o la de los receptores. La cuenta incluye los stops y delays del tramo |
| Ancla de la edición de tempo: fila actual o fila del mouse | ✅ | *Tempo → Ancla de la edición de tempo* (se recuerda; por defecto, los receptores): Ctrl+B sin selección y Ctrl+Alt+Q…P (+ L, label), que abren el editor de tempo en esa fila con el tipo listo para escribir. De la versión actual de ArrowVortex |
| Sync mode: cerrar el chart y sincronizar sólo con la música y el tempo | ✅ | *Tempo → Modo sincronía (sin chart)*: sin notas, con el waveform, los beats y el tempo de la canción; los cambios de tempo van a la canción. Elegir un chart vuelve a él. Una canción sin charts se abre así, para sincronizarla antes de crear el primero |
| Convertir la selección en stop / stutter | ✅ | Menú *Tempo* y editor de tempo; el stutter no desfasa lo que sigue |
| Seleccionar segmentos de tempo por tipo | ✅ | *Editar → Seleccionar cambios de tempo*, dentro de la región o en todo el chart; también con el mouse (clic, Shift+clic, rectángulo) |
| Abrir el editor al seleccionar una sola caja de tempo, como opción (*Selection Tempo Editor*) | ✅ | *Tempo → Abrir el editor al seleccionar una caja de tempo* (se recuerda). De la versión actual de ArrowVortex |
| Copiar / pegar datos de tempo | ✅ | Ctrl+C / Ctrl+V con cajas de tempo seleccionadas (solas o con notas, también entre ventanas) y menú *Tempo* |
| Stream breakdown (copiar al portapapeles) | ✅ | En *Propiedades del chart*, con la notación de ArrowVortex: `16 /8/ *4*`, y con *Mostrar todo* (se recuerda) compás por compás, también con los descansos: `16 (4) /8/ *4*`. Sin su modo comprimido (`16-8/32`). Cada tramo es un botón que lo selecciona, con el total de compases de stream y su equivalente en 1/16. Sin dos fallas de ArrowVortex: el último compás tomaba el tipo del anterior, y un compás vacío después de un stream salía como un stream de un compás |
| Tempo breakdown (los cambios de tempo por tipo; clic para ir) | ✅ | *Todos los segmentos* del editor de tempo (Shift+T), con *ir* y quitar |
| Lista de labels: ir a cada uno y copiarlos al portapapeles (*Labels…*) | ✅ | *Tempo → Lista de labels…*: el label del cursor (escribirlo lo crea, borrarlo lo quita), la lista en tiempo, beat o fila (clic para ir) y *Copiar*. De la versión actual de ArrowVortex |

## 9. Audio

| Función | Estado | Notas |
|---|---|---|
| Reproducir / pausar sincronizado | ✅ | |
| Formatos ogg, mp3 y wav | ✅ | También flac |
| Volumen | ✅ | |
| Silenciar (mute) | ✅ | Tecla M o *Audio → Silenciar la música*: como en ArrowVortex, calla sólo la música (los ticks siguen sonando) y cambiar el volumen quita el silencio |
| Velocidad de reproducción | ✅ | |
| Restablecer volumen y velocidad (al 100 %) | ✅ | *Audio → Restablecer volumen y velocidad* (también quita el silencio) |
| Tick de beat / tick de notas | ✅ | Sonidos sintetizados |
| Ajuste de latencia de los ticks (tickOffsetMs) | ✅ | *Audio → Latencia de los ticks*, de −500 a 500 ms, se oye al momento y se guarda (en ArrowVortex sólo se cambia en `settings.txt`) |

## 10. Herramientas y configuración

| Función | Estado | Notas |
|---|---|---|
| Dancing Bot (pies sobre el pad, crossovers, footswitches) | ❌ | |
| Generar notas (aleatorias, con espaciado y repetición máxima) | ❌ | |
| Registro de mensajes (F2) | ✅ | Todos los mensajes de la sesión (hasta 500) con hace cuánto salieron; *Copiar todo* y *Limpiar* |
| Registro de depuración | 🟡 | Sólo los errores inesperados, con su backtrace, en `errores.log` (carpeta de datos) |
| Ventana de atajos (F1) | ✅ | |
| Acerca de (versión, créditos y licencia) | ✅ | *Ayuda → Acerca de Step Charter*, con el enlace al repositorio y la carpeta de datos |
| Atajos configurables (`shortcuts.txt`) | ❌ | |
| Ajustes guardados entre sesiones | ✅ | Vista, recientes, snap, volumen, latencia de los ticks, noteskin, minimapa, avanzar al poner una nota, ir al cambio al deshacer, intervalo del autoguardado, buscar actualizaciones al abrir, notas visibles, elementos de la barra de estado, abrir el editor de la caja de tempo, anclas de la edición de tempo y del visual sync, tamaño de la interfaz, tema y ajustes del waveform |
| Diálogos fijables (pin) y su posición guardada | ✅ | Pin en la barra de título de las ventanas (tempo, propiedades, F1, F2, *Acerca de*…): fijada no se mueve. La posición y el pin se recuerdan |

---

## 11. Extras de Step Charter que no tiene ArrowVortex (ya hechos)

- ✅ Formato de notas StepF2/StepP1: `{110}`, `{2m8}`, `{2|n|1|0}`; los tipos desconocidos se conservan.
- ✅ Pump Co-op (`pump-double-p` de StepF2): de 2 a 5 jugadores con `#PLAYERS`, el jugador en cada nota o en bloques `&` (`#SEPARATENOTES`); en la lista, CO-OP x2 … x5. Los `-p` de un jugador son Single y Double Performance (`pump-single-p` no se ofrece al crear charts).
- ✅ Colores e insignia con el número de jugador en cada nota co-op: P1 rojo, P2 azul, P3 amarillo, P4 verde y P5 rosado, como el noteskin de Phoenix.
- ✅ Co-op: ver un solo jugador (los demás atenuados; las notas nuevas van a él) y aviso de choques entre jugadores (dos en la misma flecha: mismo panel y fila, o una nota en el hold de otro), marcados en rojo y con ◀ ▶ para recorrerlos. Para cualquier número de jugadores.
- ✅ Noteskins pump de StepMania/XSanity/StepF2, con sprite sheets animados, `.redir`, fallback a `default` y noteskins "rhythm" coloreados por cuantización y, en co-op, el noteskin de cada jugador según `#PRELOADNOTESKIN`.
- ✅ Importar noteskins del simulador instalado (*Vista → Noteskin → Importar…*): busca XSanity, StepF2/P1, StepMania, ITGmania u OutFox en las unidades, o una carpeta elegida, y los copia a la carpeta de datos de la app. No se distribuyen noteskins de terceros.
- ✅ Notas, holds y receptores animados y con brillo al ritmo del BPM durante la reproducción.
- ✅ Al pegar notas, los jugadores se adaptan al chart de destino (co-op ↔ un jugador).
- ✅ Selección por jugador (co-op) y por notas especiales de StepF2; los filtros se aplican dentro de una región, así se puede copiar, borrar o espejar sólo las minas, sólo P2, etc.
- ✅ Vista de juego (Shift+G): vista por filas con `#SCROLLS` y el zoom de `#SPEEDS` según la posición, con speed y scroll actuales en la barra de estado.
- ✅ Zonas de gimmicks sobre el chart: warps (morado), fakes (rayado), stops y delays (rojo / naranja, con su duración en la vista por tiempo), transiciones de speed (franja azul a la derecha) y scrolls (franja a la izquierda: cian > 1, verde < 1, amarillo = 0, magenta = hacia atrás).
- ✅ Minimapa con zoom propio para *Notas* y para *Densidad* (Ctrl+rueda) y opción de ver todo el chart en pantalla.
- ✅ Cambios de tempo en el minimapa: marcas de BPM, stops, delays y warps a la izquierda de los carriles y de speeds, scrolls y fakes a la derecha (con los tramos de scroll coloreados según el ratio y las transiciones de speed), zonas de warps, fakes, stops y delays detrás de las notas, y con el mouse quieto encima, qué cambio es y en qué compás.
- ✅ Editor de tempo: lista de todos los segmentos del chart con "ir" y borrar.
- ✅ Editor junto a la caja de tempo seleccionada: valor, ×2 / ÷2, borrar, ir al beat y **mover la caja a otro beat** (ArrowVortex no permite moverla).
- ✅ Propiedades de la canción con editor de los demás tags (los de XSanity/StepF2: `#CATEGORY`, `#SONGTYPE`…).
- ✅ Charts co-op nuevos con número de jugadores (`#PLAYERS`), y deshacer para propiedades, charts nuevos y borrados.
- ✅ Convertir entre single, half-double y double al crear un chart (*Nuevo chart → Copiar las notas*): cada nota conserva su flecha; a single se juntan los dos pads, a half-double las esquinas de afuera pasan a la misma flecha del otro pad, y un single va al pad que se elija.
- ✅ Guardado sin pérdidas: conserva tags desconocidos (`#QUESTMODS`, `#HEARTS`…) y el texto exacto de los charts sin editar; cada guardado pasa por un archivo temporal, así un corte de luz no deja el archivo a medias.
- ✅ Autoguardado y recuperación: con cambios sin guardar, una copia aparte cada 2 minutos (*Archivo → Autoguardado*: 1, 2, 5, 10 o desactivado); si la app se cierra mal, al abrirla ofrece recuperar o descartar esos cambios. Cada ventana tiene su copia.
- ✅ Si la app falla por un error inesperado, guarda al momento la copia de los cambios, avisa con el error y lo anota en `errores.log`.
- ✅ Actualizador: avisa cuando hay una versión nueva en GitHub (abre la ventana *Actualizaciones* una vez por versión) y la instala desde la app (*Ayuda → Buscar actualizaciones*), comprobando su SHA-256; también `--actualizar` desde la consola. Las novedades se ven con su formato (títulos, listas, cursiva).
- ✅ Verificador de biblioteca: `--check <carpeta>` carga, guarda y vuelve a leer cada simfile.
- ✅ Importar UCS de Andamiro (*Archivo → UCS de Andamiro…*, abrir o arrastrar un `.ucs`): Single,
  Double, S-Performance y D-Performance; el primer Delay es el offset y los demás, delays; las
  directivas que no son oficiales (`:Speed=`, `:Noteskin=`) se ignoran con aviso. Comparado con
  la conversión del propio XSanity, las notas suenan en el mismo momento. La ventana aclara que
  el UCS es para jugar en la máquina con las canciones originales (no para XSanity) y enlaza a
  las muestras oficiales de ucs.piugame.com. Una canción abierta desde una muestra oficial
  (`CS###.ucs`) guarda en el `.ssc` el BPM y el Delay oficiales (`#UCSSAMPLE`): el BPM queda
  bloqueado (panel, editor de tempo, herramientas, detector y visual sync, que mueve el offset)
  y el offset se puede mover para acomodar el audio, con un aviso si se corre más de un cuarto
  de beat; al exportar se usará el Delay oficial. *Propiedades de la canción* permite
  desbloquearla.
- ✅ Opciones de línea de comandos: `--chart`, `--beat`, `--view`, `--select`, `--mirror`, `--tempo`, `--select-tempo`, `--minimap`, `--noteskin`, `--dialog`, `--snap`, `--player`, `--interfaz`, `--tema`.
- ✅ Fuentes del sistema para títulos en coreano, japonés y chino.
- ✅ Tamaño de la interfaz (*Vista → Tamaño de la interfaz*, de 100 % a 150 %): agranda los menús, las
  ventanas, los paneles y la barra de estado sin cambiar el notefield.
- ✅ Tema (*Vista → Tema*): oscuro, claro, el de Windows, seis temas con nombre (Pizarra
  Ejecutiva, Bosque Nocturno, Grafito y Ámbar, Índigo Profundo, Papel Tinta y Arena Suave) o
  personalizado (color de fondo y de acento). El notefield y el minimapa siguen oscuros con
  cualquiera.
- ✅ Panel con conteo de pasos, saltos, holds, rolls, minas y fakes, y avisos de lectura (colas sin hold, etc.).
- ✅ Repetir una región en bucle para afinar la sincronía (L o *Audio → Repetir en bucle*): la
  selección o, sin selección, el compás del cursor; otra vez L lo quita. El salto al inicio es
  exacto, con el tick del inicio; la región sigue a las notas si cambia el timing, y se marca en
  el notefield, el minimapa y la barra de estado.

## 12. Ideas para añadir

Propuestas iniciales (se pueden quitar o reordenar):

- [ ] Interpretar las notas especiales de StepP1 (`h`, `p`, `Y`, `v`, `w`…) con icono y descripción.
- [ ] Editar los atributos StepF2 de cada nota (fake, hidden, sudden, vanish, jugador).
- ~~Poner, mover y estirar notas con el mouse.~~ Descartada: ArrowVortex no lo tiene, los holds
  ya se ponen y recortan con las teclas y las notas se mueven cortando y pegando.
- [x] Co-op: reasignar el jugador de una selección (`/` con notas seleccionadas).
- [x] Co-op: mostrar sólo un jugador y avisar si dos jugadores chocan (0.6.0).
- [x] Importar UCS (Andamiro) (0.9.0).
- [ ] Exportar UCS (Andamiro).
- [x] Convertir entre estilos pump: single ↔ double ↔ half-double (0.6.0).
- ~~Validador de charts con lista navegable (holds sin cola, notas en warps, saltos imposibles…).~~
  Descartada (2026-12-03): los errores se ven al probar la canción, y es difícil generalizar qué
  es un error o un aviso.
- [x] Estadísticas: NPS y gráfico de densidad, en *Propiedades del chart* (0.8.0).
- [x] Stream breakdown, con la notación de ArrowVortex (la de ITG) (0.8.0).
- [x] Estimar el nivel, entrenado con los charts oficiales de pump (0.8.0).
- ~~Comparar dos charts (diff visual).~~ Descartada (2026-12-04): ArrowVortex no lo tiene y no
  se le vio mucho uso.
- [ ] Modo práctica: jugar el chart con el teclado, con juicios, o autoplay.
- [x] Repetir una región en bucle para afinar la sincronía (0.7.0).
- [x] Autoguardado y recuperación tras un cierre inesperado (0.5.0).
- [ ] Plantillas de patrones pump (drills, runs, brackets, twists).
- [ ] Navegador de la biblioteca de canciones con búsqueda.
- [ ] Vista previa del video de fondo (`#PREVIEWVID` / BGCHANGES).
- [ ] Interfaz en español e inglés y colores configurables.

### Ideas del usuario

- [x] Minimapa a la derecha con todo el chart, recuadro de la vista y navegación con click.
- [x] Minimapa que se desplaza con canciones largas (como ArrowVortex) y más legible en singles.
- [x] Zoom independiente del minimapa en modo notas y densidad.
- [x] El cursor no baja del compás 0 al navegar.
- [x] El minimapa llega al tope de arriba y el cursor no pasa del final de la canción.
- [x] Click en el fondo no mueve el chart (sólo el click sobre las columnas).
- [x] Como en ArrowVortex: el clic izquierdo no mueve el cursor (sólo selecciona o quita la selección); el clic del medio lo lleva a esa fila.
- [x] Holds que relucen al ritmo del BPM.
- [x] Usar los noteskins de XSanity.
- [x] No distribuir noteskins de terceros: botón para importarlos del simulador que tenga el usuario.
- [x] Nombre del proyecto: Step Charter.
- [x] Los holds terminan visualmente en el snap donde se colocan (remate centrado en la fila final).
- [x] Gimmicks visibles en el chart: vista de juego con speeds y scrolls, y zonas de warps, fakes, stops y delays.
- [x] Seleccionar las cajas de BPM, scrolls, warps… en el notefield para cambiar su valor y copiarlas sin seleccionar las flechas.
- [x] Actualizador: avisar cuando hay una versión nueva y actualizar desde la app (0.5.0).
- [x] Ver los cambios de BPM y de gimmicks (speeds, scrolls, etc.) en el minimapa.
- [x] Al crear un chart, copiar los cambios de BPM del chart actual (activado) y, aparte, sus gimmicks: stops, delays, warps, compases, ticks, combos, speeds, scrolls, fakes y labels (desactivado).
- [x] Quitar el single co-op (casi no se usa) y llamar «Pump Co-op» al double co-op, con 2 a 5 jugadores y los colores del noteskin de Phoenix (rojo, azul, amarillo, verde y rosado).
- [x] Marcar Pump Couple y Pump Routine como estilos de StepMania 5.
- [ ] Aplicación en inglés (justo antes de la 1.0).
- [ ] Exportar un video del chart (experimental, en la 1.0).
- [ ] Marcar el final de la canción con `#LASTSECONDHINT`, el *Last second hint* de XSanity.
  Postergado (se sacó de la 0.7.0 el 2026-12-02): en XSanity la canción siempre suena hasta que
  se acaba el audio, con el tag o sin él; el tag sólo mueve hasta dónde llegan la barra de
  progreso y el tiempo restante. Para cortar una canción hay que cortar el audio.
- [ ] Exportar la canción en un `.zip` listo para compartir, instalarla en otro simulador y
  manejar los grupos y carpetas de la biblioteca (0.11.0).
- [ ] Discord Rich Presence: mostrar en Discord que se está charteando (opcional, en la 1.0).
- [x] Tamaño de la interfaz configurable: menús, ventanas, paneles y barra de estado (0.7.0).
- [x] Tema de la app: oscuro, claro, el de Windows, seis temas con nombre o personalizado por color (0.7.0).
- [ ] Modificadores de StepMania (`#ATTACKS`, como en las canciones `[QUEST]` y `[TIMING]` de ITG
  STAMINA): editarlos y ver su efecto (receptores que desaparecen, notas que giran, columnas que
  se mueven…); los mods en Lua quedan fuera (0.10.0).

_(Se irán agregando aquí a medida que las menciones.)_

---

## 13. Hoja de ruta

Orden acordado el 2026-11-29, después de publicar la 0.4.0; el 2026-12-01 se sumaron el
tamaño del texto, el tema, `#LASTSECONDHINT` (sacado el 2026-12-02, ver las ideas), la 0.10.0
(Biblioteca) y Discord; el 2026-12-04 se sumó la 0.10.0 (Modificadores) y la Biblioteca pasó a
la 0.11.0. Cada versión se arma con PRs pequeños; al terminar una función se marca arriba y
también aquí.

### 0.5.0 — No perder trabajo y actualizarse

- [x] Autoguardado cada pocos minutos y, al abrir, ofrecer recuperar lo que no se guardó.
- [x] Guardado seguro: escribir primero a un archivo temporal y después reemplazar el `.ssc`
  (si se corta la luz a mitad, el archivo no queda cortado).
- [x] Si la app falla, guardar una copia de recuperación y un registro del error.
- [x] Actualizador: revisar las Releases de GitHub, avisar, descargar el `.zip`, comprobar su
  SHA-256 (que `release.yml` lo publique) y reemplazar el `.exe`.
- [x] Ventana *Acerca de* (versión, créditos, licencia, buscar actualizaciones) e historial de
  mensajes (F2).
- [x] Detalles de ArrowVortex: limpiar recientes, restablecer el zoom, restablecer volumen y
  velocidad, mostrar u ocultar las notas, opción para no abrir el editor al seleccionar una
  caja de tempo y la posición del mouse en la barra de estado.

### 0.6.0 — Edición para pump

- [x] Antes de empezar: partir `src/app.rs` en módulos (menús, teclado y mouse, ventana de
  tempo, paneles), sin cambios visibles.
- [x] Pegar sin borrar lo que hay (*Insert Paste*, Ctrl+Shift+V).
- [x] Cursor sin snap.
- [x] Recuantizar.
- [x] Co-op: ver un solo jugador y avisar cuando dos jugadores chocan.
- [x] Convertir entre single, double y half-double.
- Los atributos StepF2 y las notas especiales de StepP1 pasaron a la 0.9.0 (falta entender el
  formato).

### 0.7.0 — Tamaño de la interfaz, tema y sincronía

Primero la interfaz: el texto chico molesta desde ya, y el tema conviene tenerlo antes de las
ventanas nuevas de las próximas versiones (validador, estadísticas, biblioteca), así nacen con
los colores del tema.

- [x] Tamaño de la interfaz (*Vista → Tamaño de la interfaz*, de 100 % a 150 %, se recuerda): agranda los
  menús, las ventanas, los paneles y la barra de estado. Hoy todo usa el tamaño por defecto de
  egui (12,5 px). El notefield no cambia (para eso está la escala de las notas) y
  Ctrl + / Ctrl − siguen cambiando la escala de las notas.
- [x] Tema (*Vista → Tema*, se recuerda): oscuro (el de hoy), claro, el de Windows, seis temas
  con nombre (cuatro oscuros y dos claros, con su fondo, superficie, acento y texto) o
  personalizado (se eligen el color de fondo y el de acento, y lo demás se calcula de ésos).
  Los colores fijos de los paneles, la barra de estado y las ventanas (avisos, errores, *sin
  guardar*, tipos de chart…) quedaron en una paleta con una versión para fondo oscuro y otra
  para fondo claro. El notefield y el minimapa siguen oscuros con cualquier tema, como en el juego.

Después, la sincronía:

- [x] Visual sync (B / Alt+B) y editar el tempo en la fila del mouse (*Tempo → Ancla…*).
- [x] Repetir una región en bucle (L o *Audio → Repetir en bucle*).
- [x] Ajustes del waveform y filtro de frecuencias (*Vista → Ajustes del waveform*).
- [x] Detección automática de BPM y offset (*Tempo → Detectar BPM y offset…*).
- [x] Lista de labels y *sync mode* (*Tempo → Lista de labels…* y *Tempo → Modo sincronía*).

### 0.8.0 — Analizar el chart

- [x] Estadísticas en *Propiedades del chart*, como ArrowVortex: conteo de notas (cada tipo las
  selecciona), NPS promedio y máximo y gráfico de densidad de toda la canción.
- [x] Stream breakdown con la notación de ArrowVortex (la de ITG), para copiar al portapapeles.
  El tempo breakdown de ArrowVortex ya estaba: es *Todos los segmentos* del editor de tempo.
- [x] Estimar el nivel, como ArrowVortex pero entrenado con los charts oficiales de pump (de 1st
  a Phoenix 2; los demás packs usan niveles de ITG) y con medidas propias de pump además de la
  densidad, en la escala de Phoenix. Acierta con ±1 en 7 de cada 10 charts de Phoenix.

El validador de charts se descartó (2026-12-03): los errores se ven al probar la canción, y es
difícil generalizar qué es un error o un aviso. Comparar dos charts también se descartó
(2026-12-04): ArrowVortex no lo tiene y no se le vio mucho uso.

### 0.9.0 — Formatos

- [x] Importar UCS (Andamiro): como chart nuevo de la canción abierta, con su propio tempo, o
  como canción nueva con el audio del mismo nombre (las muestras `CS###.ucs` + `CS###.mp3` de
  ucs.piugame.com). Desde una muestra oficial, el BPM queda bloqueado y el offset sólo acomoda
  el audio (hay muestras cuyo mp3 viene corrido respecto de su Delay, como CS833).
- [ ] Exportar UCS (Andamiro), para subirlo a ucs.piugame.com y jugarlo en la máquina: el
  archivo debe llamarse `CS###.ucs` (el número de la canción) y llevar el BPM y el Delay de la
  muestra oficial de la canción (los guardados en `#UCSSAMPLE`, aunque se haya movido el
  offset).
- [ ] Guardar `.sm` y *Guardar como* `.sm`.
- [ ] Simfile anterior / siguiente de la carpeta (Shift+F5/F6).
- [ ] Editar los atributos StepF2 de cada nota (fake, hidden, sudden, vanish, jugador) y ver
  las notas especiales de StepP1 con su ícono. Antes hay que investigar el formato con StepF2
  y StepP1 instalados: lo único documentado es la forma con barras `{tipo|atributo|fake|x}`,
  que en la biblioteca sólo usan 3 canciones, mientras que casi todas usan la forma compacta de
  tres caracteres (`{110}`, `{108}`, `{M08}`, `{h08}`, `{1m8}`, `{10a}`…), que no está
  documentada en ninguna parte. Mientras tanto, esos tokens se leen y se guardan sin cambios.

### 0.10.0 — Modificadores (attacks)

Los modificadores de StepMania 5 (XSanity tiene los de la 5.0) que los charts ponen en
`#ATTACKS`: desde un segundo de la canción y por un tiempo, cambian cómo se ven las notas y los
receptores (que desaparezcan, giren o se muevan). En la biblioteca los usan 115 simfiles, casi
todos de ITG STAMINA, además de R.I.P y Destr0yer (Phoenix) y POINT ZERO 2 (XX). Hoy se leen y
se guardan sin cambios, pero no se ven; ArrowVortex tampoco los muestra.

- [ ] Ver y editar los attacks: cajas en el notefield y el minimapa, lista de attacks y ventana
  para crear o editar cada uno (inicio, duración y mods, con su fuerza y su rapidez), de la
  canción o del chart.
- [ ] Calcular qué mods están activos en cada momento y con qué fuerza (con la transición de
  cada uno) y mostrarlos en el cursor.
- [ ] Ver el efecto en la vista de juego (con la música pausada, como queda en el segundo del
  cursor). Primero los mods planos, que son casi todo lo que se usa: `centered`, `stealth`,
  `beat`, `flip`, `drunk`, `dizzy`, `mini`, `invert`, `reverse`, `tipsy`, `wave`, `dark`,
  `confusion`, `blink`, `tornado`, `sudden`, `hidden`, `alternate` y las velocidades (`3x`).
  Las fórmulas se portan de StepMania 5.0 (licencia MIT).
- [ ] Después, los mods en 3D, con perspectiva: `distant`, `hallway`, `overhead`, `twirl`,
  `roll` y `bumpy`.

Los mods en Lua (`#FGCHANGES` con una carpeta y su `default.lua`, como en las canciones
`[QUEST]`) quedan fuera: son programas que corren dentro del juego. Sólo se avisará que la
canción los tiene. La meta es el mismo movimiento que en XSanity, no que se vea igual píxel por
píxel.

### 0.11.0 — Biblioteca

- [ ] Navegador de la biblioteca con búsqueda: los grupos y canciones de la carpeta `Songs` del
  simulador.
- [ ] Manejar grupos y carpetas: canción nueva dentro de un grupo, renombrar o mover canciones y
  marcarlas como terminadas (el prefijo `[done]` en la carpeta).
- [ ] Exportar la canción en un `.zip` listo para compartir: la carpeta de la canción con sólo
  los archivos que usa el simfile (`.ssc`, audio, fondo, banner…), sin los `.bak`.
- [ ] Instalar la canción en otro simulador detectado (XSanity, StepF2/P1, StepMania, ITGmania u
  OutFox), buscándolos como al importar noteskins.

### Después, hacia la 1.0

Dancing Bot adaptado a pump (crossovers, brackets, twists), atajos configurables (útil con
teclados en español), modo práctica (jugar el chart o verlo en autoplay) y plantillas de
patrones.

### Justo antes de la 1.0 — Interfaz en inglés

Se deja para el final porque las versiones anteriores suman muchas ventanas nuevas: con la
interfaz casi terminada se traduce una sola vez.

- [ ] Traducir la interfaz (unos 900 a 1.000 textos: menús, ventanas, mensajes, ayudas,
  barra de estado, avisos y `--check`). Cada texto pasa por una función de traducción cuya
  clave es el texto en español; lo que falte traducir se ve en español.
- [ ] *Idioma* en el menú: por defecto el de Windows, y se recuerda. Cuidar las frases con
  números y plurales ("12 notas pegadas").
- [ ] Desde ahí, cada función nueva trae sus textos en los dos idiomas.
- [ ] Traducir las imágenes de `docs` (por ahora, `estimador-nivel.png`: su fuente es
  `estimador-nivel.html`).
- Un `README` en inglés se puede adelantar en cualquier momento (sólo es documentación).

### 1.0.0 — Exportar video del chart (experimental)

- [ ] Exportar un `.mp4` del chart como se juega: vista de juego con gimmicks, fondo,
  receptores que brillan y el audio sincronizado, para compartir vistas previas.
- [ ] Reloj propio al exportar (1/60 s por cuadro, no en tiempo real, así no se pierden
  cuadros), con lo que ya hace el autoplay del modo práctica.
- [ ] Cada cuadro se toma con la captura de la ventana de egui (reutiliza todo el dibujo
  actual) y se codifica con ffmpeg junto con el audio (H.264 + AAC). Pide ffmpeg instalado o
  lo descarga aparte la primera vez; no va en el `.zip` (unos 100 MB).
- [ ] Diálogo: todo el chart o la selección, resolución y cuadros por segundo, con progreso y
  cancelar.
- Límites de esta primera versión: la resolución depende del tamaño de la ventana y ésta debe
  quedar visible mientras exporta. Más adelante se podría dibujar fuera de pantalla, a
  cualquier resolución.

También en la 1.0.0:

- [ ] Discord Rich Presence (opcional, desactivado por defecto): mostrar en el perfil de Discord
  que se está charteando con Step Charter y qué canción. Se conecta con la app de Discord abierta
  en el mismo PC y necesita una aplicación registrada en Discord (su *client ID*).

### Al final o descartadas (poco valor para pump)

Poner, mover y estirar notas con el mouse (sacado de la 0.6.0 el 2026-11-30), abrir `.dwi` y
`.osu`, exportar notas como Lua, convertir ITG couples ↔ routine, noteskins propios de
ArrowVortex y clásico por cuantización, estilos configurables, convertir la música a otros
formatos, notefield de vista previa al lado y validador de charts (sacado de la 0.8.0 el
2026-12-03).

### En paralelo (PRs `chore:`)

- [x] Sin avisos de `cargo clippy` (2026-12-02: se arreglaron los 30 que daba). No va en el CI,
  porque cada versión de Rust trae avisos nuevos: cada PR revisa los suyos antes de fusionar.
- [ ] Simfiles de prueba propios (sin canciones con derechos) para correr el `--check` en el CI.
- [ ] Decidir si se adopta `rustfmt` (un PR sólo de formato).
