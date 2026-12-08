# Step Charter

Editor de charts para **Pump It Up** (archivos `.ssc` de StepMania 5 / StepF2 / XSanity),
escrito en Rust y **basado profundamente en [ArrowVortex](https://github.com/uvcat7/ArrowVortex)**.

> **Basado en ArrowVortex.** Step Charter es una reimplementación de ArrowVortex en Rust,
> enfocada en los modos de pump (5, 6 y 10 flechas, y co-op). Casi todo viene de ArrowVortex:
> la idea, la interfaz, los menús y diálogos, los atajos de teclado, el comportamiento del
> editor (vista por tiempo, snaps, selección, espejos, editor de tempo…), los mapeos de
> estilos, las texturas del noteskin pump y de los diamantes del snap, y el ícono. Se reescribió en Rust tomando
> ArrowVortex 1.0.1 como modelo, función por función. Sin ArrowVortex este proyecto no
> existiría: el mérito del diseño original es de sus autores.

## Estado actual

- **Lectura de `.ssc` y `.sm`**, incluido el split timing (timing propio por chart), que usan
  5706 de los 7113 charts de la biblioteca de prueba.
- **UCS de Andamiro** (*Archivo → UCS de Andamiro (para jugar en la máquina)…*), para el canal
  U.C.S de las máquinas, con las canciones originales (para XSanity sirve el `.ssc`): la ventana
  explica cómo hacer uno sincronizado a partir de la muestra oficial de la canción (`CS###.ucs` +
  `CS###.mp3`, con enlace a la página de muestras de ucs.piugame.com), abre una muestra como
  canción nueva o agrega un `.ucs` como chart de la canción abierta, con su propio tempo. Abrir
  o arrastrar un `.ucs` también funciona. En una canción abierta desde una muestra oficial, el
  BPM queda bloqueado y el offset se puede mover para acomodar el audio (hay muestras cuyo mp3
  viene corrido), porque al exportar se usará el Delay oficial, el de la máquina.
- **Estilos**: `pump-single` (5), `pump-halfdouble` (6), `pump-double` (10), `pump-couple` y
  `pump-routine` (10, de StepMania 5: en Pump no se usan) y **Pump Co-op** (`pump-double-p` de StepF2, de 2 a 5 jugadores con
  `#PLAYERS`, que en la lista de charts se ven como CO-OP x2 … x5). Los Single y Double
  Performance de StepF2 (`pump-single-p` y `pump-double-p` de un jugador) se leen y se guardan.
  Los charts dance también cargan (con un noteskin vectorial).
- **Notas de StepF2/StepP1**: tokens `{110}`, `{2m8}`, `{2|n|1|0}` (fake), jugador por nota,
  bloques por jugador con `&` (`#SEPARATENOTES:YES`). Los tipos especiales que todavía no
  interpretamos se dibujan con su letra y se guardan sin cambios.
- **Timing**: BPMs, stops, delays y warps con el mismo orden de procesamiento que
  StepMania 5. Se dibujan también time signatures, tickcounts, combos, speeds, scrolls,
  fakes y labels.
- **Vista**: por tiempo (como ArrowVortex) o por filas, zoom, tamaño de notas, reverse,
  waveform (con colores, forma, suavizado y filtro de frecuencias en *Vista → Ajustes del
  waveform*), fondo de la canción y compases según las time signatures. Los menús, las
  ventanas, los paneles y la barra de estado se agrandan en *Vista → Tamaño de la interfaz* (de
  100 % a 150 %), y *Vista → Tema* elige el tema oscuro, el claro, el de Windows, uno de los
  seis temas con nombre o uno con tus colores (el notefield y el minimapa siguen oscuros).
- **Minimapa** a la derecha (Shift+M), en modo notas o densidad: escala fija que se desplaza
  con el chart (como en ArrowVortex), recuadro de la parte visible, click o arrastre para
  navegar, rueda para avanzar de compás en compás y Ctrl+rueda para el zoom (cada modo guarda el suyo).
  Marca los cambios de tempo a los lados (BPM, stops, delays y warps a la izquierda; speeds,
  scrolls y fakes a la derecha) y las zonas de warps, fakes, stops y delays; con el mouse quieto
  sobre una marca se ve qué cambio es.
- **Noteskins** (*Vista → Noteskin*): la app trae el noteskin pump de ArrowVortex y uno
  vectorial. Los noteskins de tu simulador se importan con *Importar noteskins de un
  simulador…*: Step Charter busca XSanity, StepF2/StepP1, StepMania, ITGmania u OutFox en
  tus unidades (o eliges la carpeta a mano) y copia sus noteskins pump a la carpeta de datos
  de la app (`%APPDATA%\Step Charter\data\noteskins\pump`). Sin importar nada, también se
  leen los noteskins del simulador de la canción abierta (la carpeta `NoteSkins` junto a
  `Songs`). En co-op, cada jugador usa el noteskin de `#PRELOADNOTESKIN`. Notas, holds y
  receptores se animan con el beat.
- **Audio**: mp3/ogg/wav/flac, reproducción sincronizada, velocidad, volumen, silenciar la
  música (M), ticks de beat y de notas con ajuste de latencia, y repetir en bucle la selección
  o el compás del cursor (L) para afinar la sincronía.
- **Edición**: poner y quitar notas con 1..0 (si mantienes la tecla y mueves el cursor se
  crea un hold; con Shift, un roll), minas con Alt, jugador activo en co-op (`/`),
  deshacer/rehacer, selección por región (Tab, mouse, Ctrl+A) y por tipo de nota
  (pasos, saltos, minas, holds, rolls, fakes, cuantización, jugador), copiar/cortar/pegar,
  pegar sin borrar lo que ya hay (Ctrl+Shift+V), borrar y espejo horizontal/vertical/completo.
- **Transformar notas** (*Editar*): convertir notas ↔ minas, fakes y lifts, holds → pasos o
  minas y holds ↔ rolls (tecla º, bajo Esc); escalar 2:1, 3:2, 4:3, 1:2, 2:3 y 3:4; recuantizar
  al snap sin desfasar las notas (Ctrl+R); cambiar de
  lado (en double, del pad de P1 al de P2) y, en co-op, pasar la selección al jugador
  siguiente (`/`). Los tokens de StepF2 se actualizan.
- **Canción y charts**: simfile nuevo desde un audio, nuevo chart (Shift+N, que trae los cambios
  de BPM del chart actual y, si se marca, sus gimmicks, y puede copiar las
  notas del chart actual convirtiéndolas entre single, half-double y double), borrar chart
  (Ctrl+Supr), propiedades del chart (Shift+C, con el nivel estimado, el conteo de notas, las
  notas por segundo, el gráfico de densidad y el stream breakdown; cómo se calcula el nivel
  estimado está en [docs/estimador-nivel.png](docs/estimador-nivel.png)) y de la canción (Shift+P): textos, archivos,
  Display BPM, preview (marcada en el notefield y el minimapa mientras la ventana está abierta)
  y los demás tags.
- **Timing de la canción y de cada chart**: el offset y el BPM de la canción se editan en el
  panel izquierdo (±1/±10 ms, mover el primer beat ±½ / ±1) y se aplican a todos los charts.
  Los gimmicks y cambios de tempo son de cada chart: al editarlos en un chart que usaba el
  timing de la canción, se le crea uno propio. En *Tempo → Modo sincronía* (el *Sync mode* de
  ArrowVortex) se cierra el chart para sincronizar sólo con la música y el tempo de la canción;
  una canción sin charts se abre así.
- **Editor de tempo** (Shift+T): BPM, stops, delays y warps en el cursor y los segmentos de
  StepMania 5 (compás, ticks, combo, speed, scroll, fakes y labels) del chart actual, lista de
  todos los segmentos e insertar o borrar beats en el cursor (en este chart o en todos).
- **Herramientas de tempo** (menú *Tempo*): cambio de BPM límite (Ctrl+B), convertir la
  selección en stop o en stutter, copiar y pegar cambios de tempo, la lista de labels (ir a
  cada uno, escribir el del cursor y copiarlos) y *Detectar BPM y offset*, que propone hasta
  3 BPM de toda la canción (con su offset) o de la selección.
- **Visual sync** (mantener B o Alt+B y mover el mouse, en la vista por tiempo): la línea de
  beat del ancla va hasta el golpe del waveform y el BPM se ajusta solo. Las anclas (*Tempo →
  Ancla…*) eligen si el tempo se edita y se sincroniza en la fila del mouse o en la del cursor.
- **Cajas de tempo seleccionables**: con un clic en una caja (BPM, stop, scroll, label…) se
  abre a su lado un editor con su valor, su beat (para moverla) y *Borrar*. Con Shift+clic o
  arrastrando un rectángulo se seleccionan varias, junto con notas o solas; Ctrl+C / Ctrl+V
  las copian y pegan en el cursor y Supr las borra. *Editar → Seleccionar cambios de tempo*
  las selecciona por tipo. Al pasar el mouse por una caja se ve su ayuda.
- **Guardado seguro**: se conservan los tags desconocidos (`#QUESTMODS`, `#HEARTS`, …) y
  el texto exacto de los charts que no editaste. La primera vez que se sobrescribe un
  archivo se crea un `.bak` con el original, y cada guardado pasa por un archivo temporal,
  así un corte de luz no deja el `.ssc` a medias.
- **Autoguardado**: mientras haya cambios sin guardar, cada 2 minutos se guarda una copia
  aparte (*Archivo → Autoguardado* cambia el intervalo). Si Step Charter se cierra mal, al
  abrirlo ofrece recuperar esos cambios. Si falla por un error inesperado, guarda la copia al
  momento, avisa y anota el error en `%APPDATA%\Step Charter\data\errores.log`.
- **Actualizaciones**: al abrir, consulta a GitHub si hay una versión nueva; si la hay, abre la
  ventana *Actualizaciones* (una vez por versión; después queda el aviso en la barra de estado
  y *Ayuda → Buscar actualizaciones*), que la descarga, comprueba su SHA-256 y reemplaza el
  `.exe`. También `step-charter --actualizar` desde la consola. La búsqueda al
  abrir se desactiva en *Ayuda*.

### Extras que no tiene ArrowVortex

- **Vista de juego** (Shift+G): vista por filas con `#SCROLLS` y `#SPEEDS` aplicados como en
  StepMania 5, así los charts con gimmicks se ven como en el juego. Al reproducir, los stops
  congelan la vista y los warps saltan. La barra de estado muestra el speed y el scroll actuales.
- **Zonas de gimmicks**: warps (morado), fakes (rayado), stops y delays (rojo / naranja, con su
  duración en la vista por tiempo), transiciones de speed (franja azul a la derecha) y scrolls
  (franja a la izquierda: cian > 1, verde < 1, amarillo = 0, magenta = hacia atrás).
- **Co-op**: cada nota lleva un color y una insignia con el número de su jugador. En el panel
  izquierdo se puede ver un solo jugador (los demás quedan atenuados y las notas nuevas van a
  ése), y avisa de los choques entre jugadores (dos en la misma flecha), marcados en rojo y
  con ◀ ▶ para recorrerlos.
- **Importar noteskins** desde el simulador instalado, en vez de distribuirlos con la app.
- **Verificador de biblioteca**: `step-charter --check <carpeta>` carga todos los simfiles,
  prueba guardar y volver a leer cada uno e informa de cualquier diferencia.

## Compilar y ejecutar

```
cargo build --release
target\release\step-charter.exe [archivo.ssc | audio.ogg] [--chart N] [--beat B] [--view time|rows|game]
    [--select A:B] [--mirror h|v|hv] [--tempo] [--select-tempo tipo|todos]
    [--minimap notas|densidad] [--noteskin nombre]
    [--dialog cancion|chart|nuevo|importar|acerca|registro|atajos|tema|detectar|actualizar] [--snap N (0 = sin snap)] [--player N] [--interfaz 100..150]
    [--tema oscuro|claro|windows|personalizado|pizarra|bosque|grafito|indigo|papel|arena]
    [--simular-error]
target\release\step-charter.exe --actualizar     (busca e instala la última versión)
```

También puedes abrir archivos con Ctrl+O, desde *Archivo → Recientes* o arrastrándolos a la
ventana. Un `.ucs` arrastrado con una canción abierta se le agrega como chart nuevo.

## Atajos (F1 dentro del programa)

| Tecla | Acción |
|---|---|
| Ctrl+O / Ctrl+S / Ctrl+Shift+S | Abrir / Guardar / Guardar como |
| Espacio | Reproducir / pausa |
| ↑ ↓ / rueda | Mover el cursor según el snap (sin snap: fila por fila y la rueda, libre) |
| ← → | Cambiar el snap (sin snap, 1/4 … 1/16, 1/20, 1/24 … 1/192 y el personalizado de *Vista → Snap*) |
| Re Pág / Av Pág (Shift: beat) | Compás anterior / siguiente |
| Inicio / Fin | Inicio / final del chart |
| Ctrl+↑ / Ctrl+↓ | Inicio / final del stream |
| F5 / F6 | Chart anterior / siguiente |
| + / − , Ctrl+rueda | Zoom |
| Ctrl + / Ctrl −, Ctrl+Alt+rueda | Tamaño de las notas (1 = normal) |
| 1..9, 0 | Nota en la columna (mantener + mover el cursor = hold, hacia abajo o hacia arriba) |
| Shift+1..0 / Alt+1..0 | Roll / mina |
| Shift+J | Avanzar el cursor un snap al poner una nota (activar / desactivar) |
| / | Co-op: jugador activo o, con selección, pasarla al jugador siguiente |
| Ctrl+Z / Ctrl+Y | Deshacer / rehacer |
| Click del medio (rueda) | Llevar el cursor a esa fila |
| Click | Quitar la selección (no mueve el cursor) |
| Tab / arrastrar / Shift+click | Seleccionar región (arrastrando también se seleccionan cajas de tempo) |
| Click / Shift+click en una caja de tempo | Seleccionarla y editarla / sumarla a la selección |
| Ctrl+A / Esc | Seleccionar todo / quitar selección |
| Ctrl+Shift+A | Seleccionar todo, también los cambios de tempo |
| Ctrl+C / Ctrl+X / Ctrl+V / Supr | Copiar / cortar / pegar / borrar (notas y cajas de tempo) |
| Ctrl+Shift+V | Pegar sin borrar lo que ya hay en la región (*Insert Paste*) |
| Y / T / G | Espejo horizontal / vertical / completo |
| Ctrl+R | Recuantizar: las notas seleccionadas fuera del snap van a la línea más cercana, sin desfasarlas |
| º (bajo Esc) | Holds ↔ rolls en la selección |
| Shift+T | Editor de tempo y sincronía |
| Ctrl+B | Cambio de BPM límite (en la fila del ancla o encerrando la selección) |
| B (mantener) / Alt+B | Visual sync en la vista por tiempo: llevar con el mouse la línea del ancla al golpe del waveform (B no corre lo demás, Alt+B sí) |
| Ctrl+Alt+Q…P, Ctrl+Alt+L | Editor de tempo en la fila del ancla, listo para escribir: BPM, stop, delay, warp, compás, ticks, combo, speed, scroll, fake, label |
| Shift+P / Shift+C | Propiedades de la canción / del chart |
| Shift+N / Ctrl+Supr | Nuevo chart / borrar chart |
| F2 | Registro de mensajes de la sesión |
| F3 / F4 | Tick de beat / tick de notas |
| Shift+↑↓ / Shift+←→ | Volumen / velocidad |
| M | Silenciar la música (los ticks siguen sonando) |
| L | Repetir en bucle la selección (sin selección, el compás del cursor); otra vez L lo quita |
| Shift+V / Shift+G / Shift+R | Vista por tiempo o filas / vista de juego (SCROLLS + SPEEDS) / reverse |
| Shift+M | Mostrar / ocultar el minimapa |

## Estructura

- `src/simfile/`: modelo y formatos (`msd.rs` tokenizador, `ssc.rs`/`sm.rs` carga y escritura,
  `ucs.rs` UCS de Andamiro, `notes.rs`, `timing.rs` conversión beat↔tiempo, `style.rs` estilos).
- `src/audio.rs`: decodificación (symphonia) y salida (cpal).
- `src/notefield.rs` y `src/minimap.rs`: dibujo del notefield y del minimapa.
- `src/noteskin.rs`: noteskin integrado, carga de noteskins de StepMania/XSanity, búsqueda de
  simuladores e importación.
- `src/edit.rs`: selección, portapapeles, espejo y edición de segmentos de timing.
- `src/app.rs`: interfaz (egui/eframe), entrada y edición; los diálogos están en
  `src/app/dialogs.rs`, `src/app/skins_import.rs`, `src/app/info.rs` (*Acerca de* y registro
  de mensajes) y `src/app/updates.rs` (ventana de actualizaciones).
- `src/autosave.rs`: autoguardado y recuperación; `src/crash.rs`: aviso y registro de errores;
  `src/update.rs`: actualizador (Releases de GitHub, SHA-256 y reemplazo del `.exe`).
- `src/check.rs`: verificador de biblioteca.
- `src/tempo_detect.rs`: detección de BPM y offset (golpes, intervalos, redondeo y fase); su
  ventana está en `src/app/detect.rs`.
- `assets/noteskins/pump/`: texturas del noteskin "pump" de ArrowVortex 1.0.1, incrustadas en
  el ejecutable.
- `assets/icons snap.png`: diamantes del snap de ArrowVortex 1.0.1, también incrustados.

Si pones una carpeta `noteskins/pump` junto al ejecutable (instalación portátil), también se
leen sus noteskins. Esa carpeta no se sube al repositorio.

## Limitaciones conocidas

- La resolución es de 48 filas por beat, igual que StepMania y ArrowVortex. Las medidas con
  un número de líneas que no divide 192 se redondean (en la biblioteca de prueba hay 1 entre
  468 591).

## Créditos

- Basado en [ArrowVortex](https://github.com/uvcat7/ArrowVortex) (ver arriba). Las texturas del
  noteskin pump integrado y de los diamantes del snap vienen de ArrowVortex 1.0.1, y el ícono de la app es el de
  ArrowVortex recoloreado en naranja (modificado para Step Charter en noviembre de 2026).
- Los noteskins de XSanity, StepF2, StepMania y demás simuladores pertenecen a sus autores y
  no se distribuyen con Step Charter: cada usuario los importa desde su propia instalación.

## Lista de funciones

La comparación completa con ArrowVortex (qué está hecho, parcial o pendiente), los extras
propios, las ideas por añadir y la hoja de ruta de las próximas versiones están en
[FUNCIONES.md](FUNCIONES.md).

## Cambios y cómo contribuir

- [CHANGELOG.md](CHANGELOG.md): qué trae cada versión. Los `.exe` listos para usar están en
  [Releases](https://github.com/holivares03/step-charter-rs/releases).
- [CONTRIBUTING.md](CONTRIBUTING.md): ramas, commits, pull requests y cómo se publica una versión.

## Licencia

Step Charter es software libre bajo la [GNU General Public License v3.0](LICENSE) o, a tu
elección, cualquier versión posterior (la misma licencia que ArrowVortex).
