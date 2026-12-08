# Cambios

Todos los cambios importantes de Step Charter. El formato sigue
[Keep a Changelog](https://keepachangelog.com/es-ES/1.1.0/) y las versiones siguen
[Semantic Versioning](https://semver.org/lang/es/).

## [Sin publicar]

### Agregado
- *Archivo → UCS de Andamiro (para jugar en la máquina)…*: el UCS (*User Custom Step*) es el
  formato del canal U.C.S de las máquinas de Pump It Up, para jugar tus charts con las canciones
  originales (para XSanity sirve el `.ssc` de siempre). La ventana explica cómo hacer uno que
  quede sincronizado en la máquina: descargar la muestra oficial de la canción en ucs.piugame.com
  (con enlace a la página de muestras: `CS###.ucs` y `CS###.mp3`, con el BPM y el Delay de los
  charts oficiales), abrirla aquí, chartear con el BPM de la muestra, y subir el `CS###.ucs` a
  la página para registrarlo en un Game SLOT. Tiene dos botones:
  - *Abrir una muestra*: crea una canción nueva con el `.ucs` y el audio del mismo nombre (si no
    lo hay, lo pide). También pasa al abrir un `.ucs` con Ctrl+O o al arrastrarlo sin canción
    abierta.
  - *Agregar un .ucs a esta canción*: chart nuevo de la canción abierta (también al arrastrar un
    `.ucs` sobre ella), con su propio tempo: el primer Delay del UCS es el offset, cada bloque
    con otro BPM es un cambio de BPM y los Delay de los demás bloques son delays. Si ese tempo es
    igual al de la canción, usa el de la canción.
  - Single y Double pasan a Pump Single y Pump Double; S-Performance y D-Performance, a Single
    y Double Performance. El chart queda en Edit, con el nombre del archivo como descripción y
    el nivel estimado como punto de partida (el UCS no trae nivel). Las notas que no caen en una
    fila del editor (un Split de 32, por ejemplo) se corren a la más cercana y se avisa.
    Comparado con la conversión del propio XSanity (que carga los `.ucs` de la carpeta de la
    canción), las notas suenan en el mismo momento.
  - En una canción abierta desde una muestra oficial (`CS###.ucs`), **el BPM queda bloqueado**
    y **el offset se puede mover**: en la máquina suena el audio oficial, y hay muestras cuyo
    mp3 viene corrido respecto de su propio Delay (el de *Do the Dance*, CS833, suena 174 ms
    antes que la canción, casi medio beat). El offset sólo acomoda el audio con que se chartea:
    al exportar se usará el Delay oficial, que queda guardado en el `.ssc` junto con el BPM
    (`#UCSSAMPLE`). El panel izquierdo muestra el Delay oficial y cuánto se corrió el offset,
    con un aviso si pasa de un cuarto de beat (el audio pudo haber calzado en otro beat). El
    editor de tempo, *BPM límite*, el stutter, pegar tempo y borrar cajas no tocan los BPM;
    insertar o borrar beats no corre un cambio de BPM; *Detectar BPM y offset* sólo cambia el
    offset, con un candidato del BPM oficial y si no se corre más de un cuarto de beat (con
    CS833 no se aplica: no se puede saber en qué beat calza), y el visual sync (B) mueve el
    offset en vez del BPM. *Propiedades de la canción* muestra la muestra y permite
    desbloquearla.

## [0.8.0] - 2026-12-05

Analizar el chart. *Propiedades del chart* (Shift+C) trae, como ArrowVortex, el conteo de
notas, las notas por segundo con el gráfico de densidad y el stream breakdown con la notación
de ITG, y además un nivel estimado entrenado con los charts oficiales de pump, en la escala de
Phoenix. En pump, los holds seguidos en el mismo panel cuentan como una sola pisada. La ventana
*Actualizaciones* se abre sola cuando hay una versión nueva y muestra las novedades con formato.

### Agregado
- Estadísticas en *Propiedades del chart* (Shift+C), como en ArrowVortex: el conteo de pasos,
  saltos, minas, holds, rolls y fakes (y lifts, notas especiales y notas en warps, si hay), donde
  cada tipo es un botón que selecciona esas notas; la duración (de la primera a la última
  pisada); las notas por segundo en promedio y el máximo (el mismo del minimapa en modo
  densidad; un clic lleva al tramo más denso), y el gráfico de densidad de toda la canción, con
  los colores del minimapa, la línea del cursor y la del BPM si cambia. Un clic o arrastre en el
  gráfico mueve el cursor ahí, y con el mouse encima se ve el compás, el tiempo, las notas por
  segundo y el BPM. *Copiar* copia el conteo y las notas por segundo.
- Stream breakdown en *Propiedades del chart*, con la notación de ArrowVortex (la de ITG): los
  compases seguidos con 16 filas con notas o más, como `16 /8/ *4*` (1/16, 1/24 y 1/32). Con
  *Mostrar todo* (se recuerda entre sesiones) sale compás por compás, también con los descansos
  entre paréntesis: `16 (4) /8/ *4*`. Cada tramo es un botón que lo selecciona y lleva el cursor
  a su inicio, y abajo está el total de compases de stream y su equivalente en 1/16. *Copiar*
  copia el breakdown. Comparado con ArrowVortex en 8685 charts de la biblioteca, los streams dan
  lo mismo salvo en dos fallas suyas que aquí no están: el último compás del chart tomaba el
  tipo del anterior, y un compás vacío después de un stream salía como un stream de un compás.
  El modo comprimido de ArrowVortex (`16-8/32`) no está.
- Nivel estimado en *Propiedades del chart*, junto al nivel, para single y double de pump: por
  ejemplo, «estimado ≈ 17.7», con *Aplicar* para ponerlo (nunca lo cambia solo). Como el de
  ArrowVortex mira los segundos más densos del chart, pero está entrenado con los charts
  oficiales de pump (de 1st a Phoenix 2; los demás packs usan niveles de ITG) y además mira los
  saltos, los taps con un hold apretado, cuánto se mueven los pies, los cruces, los giros (un pie
  delante del otro), los jacks y, en double, los cambios de pad. Los cruces y los giros salen de
  la forma de pisar más cómoda, no de alternar los pies siempre. Estima en la escala de Phoenix,
  que a igual chart pone más nivel que las versiones viejas. Es una guía: con los charts de
  Phoenix y Phoenix 2 acierta con ±1 en 7 de cada 10 y con ±2 en 9 de cada 10. Los gimmicks
  pueden hacerlo fallar por mucho. Cómo se calcula, con un ejemplo: `docs/estimador-nivel.png`.

### Cambiado
- Cuando hay una versión nueva, la ventana *Actualizaciones* se abre sola al abrir Step Charter
  (antes sólo se avisaba en la barra de estado). Se abre una vez por versión: si la cierras, no
  vuelve a aparecer hasta la siguiente, y queda el aviso de la barra de estado. Si al abrir está
  el aviso de recuperar copias, espera a que lo cierres. Como la ventana la abre la versión
  instalada, se nota desde la versión que trae este cambio.
- En pump, un hold que empieza en el mismo panel a un beat o menos de que termina otro hold ya
  no cuenta como una pisada nueva en la densidad del minimapa (ni en las estadísticas y el
  stream breakdown): el panel se deja apretado y sale perfect sin volver a pisar. Los holds
  cortos repetidos en un panel daban picos falsos, como 25 NPS en Phantom -Intermezzo- S7 (ahora
  4.7); en la biblioteca, el máximo bajaba 1 NPS o más en 265 de 8436 charts de pump.

### Arreglado
- Las novedades de la ventana *Actualizaciones* se veían con las marcas de Markdown a la vista
  (`###`, `*texto*`, `` `código` ``). Ahora los títulos se ven más grandes, los nombres de menú
  en cursiva, las listas con viñetas y las líneas cortadas se juntan en párrafos. El texto
  usa el tamaño normal (antes era el pequeño) y el recuadro es más alto si cabe en la pantalla.
  Se nota al anunciarse la versión siguiente a ésta: la ventana la dibuja la versión instalada.

## [0.7.0] - 2026-12-02

Tamaño de la interfaz, tema y sincronía. La interfaz se puede agrandar hasta 150 % y elegir
tema: oscuro, claro, el de Windows, seis temas con nombre o uno personalizado. Para
sincronizar llegan de ArrowVortex el visual sync (B / Alt+B) con sus anclas, repetir una región
en bucle, los ajustes del waveform con filtro de frecuencias, la lista de labels, el modo
sincronía sin chart y la detección automática de BPM y offset. Además, los paneles abren en su
ancho mínimo y tienen un máximo, y las ventanas sólo se recorren con la rueda si no caben.

### Agregado
- *Tempo → Detectar BPM y offset…*, como el *Find BPM* de ArrowVortex: analiza la música en
  segundo plano (con avance y *Cancelar*) y propone hasta 3 BPM con su porcentaje. Sin
  selección analiza toda la canción (hasta 10 minutos) y *Aplicar* cambia el BPM inicial y el
  offset de la canción en un solo paso de deshacer; de los offsets equivalentes elige el más
  cercano al actual, así las notas no se corren beats enteros. Con selección analiza ese tramo
  y *Aplicar* pone un cambio de BPM al inicio de la selección. Si el BPM entero (o el medio)
  más cercano encaja casi igual, propone ése: con 120 canciones de un solo BPM de la biblioteca
  acertó el BPM exacto (o su doble o su mitad) en 113 y el offset en el beat en 97 de ésas.
- Visual sync, como en ArrowVortex: en la vista por tiempo, mantén B y mueve el mouse para
  llevar una línea de beat hasta el golpe del waveform; el BPM se ajusta solo y al soltar B
  queda un solo paso de deshacer. B no corre lo demás (ajusta el tempo sólo entre las notas o
  cambios de tempo vecinos, a lo sumo un beat a cada lado); Alt+B cambia el BPM del cambio
  anterior y corre todo lo que sigue. En el beat 0 mueve el offset. La línea, sus límites y
  las líneas de beat se ven mientras dura. A diferencia de ArrowVortex, la cuenta incluye los
  stops y delays del tramo.
- *Tempo → Ancla del visual sync* y *Tempo → Ancla de la edición de tempo* (se recuerdan): la
  fila del mouse (la línea del snap más cercana al puntero) o la de los receptores. El visual
  sync usa la del mouse por defecto, como ArrowVortex; la edición de tempo, la de los
  receptores (como hasta ahora). Con la del mouse, Ctrl+B sin selección pone el BPM límite
  bajo el puntero.
- Ctrl+Alt+Q, W, E, R, T, Y, U, I, O, P y L (los atajos de ArrowVortex): abren el editor de
  tempo en la fila del ancla con BPM, stop, delay, warp, compás, ticks, combo, speed, scroll,
  fake o label listo para escribir. Con el ancla del mouse, el editor queda en esa fila (con
  *Seguir el cursor* para volver).
- *Tempo → Lista de labels…*, como el *Labels* de ArrowVortex: el label del cursor (escribirlo
  lo crea o lo cambia, borrarlo lo quita), la lista de labels con su posición en tiempo, beat
  o fila (un clic lleva a cada uno) y *Copiar* («posición: texto», uno por línea).
- *Tempo → Modo sincronía (sin chart)*, el *Sync mode* de ArrowVortex: cierra el chart para
  sincronizar sólo con la música, sin notas, con el waveform, los beats (y su tick) y el tempo
  de la canción. El editor de tempo, las cajas y las herramientas cambian el timing de la
  canción (el que usan los charts sin timing propio), e insertar o borrar beats va a la canción
  y a todos los charts. Elegir un chart (o *Volver a…* en el panel izquierdo) vuelve a él.
- *Vista → Ajustes del waveform* (el botón *Ajustes…* junto a *Mostrar waveform*), como el
  *Waveform settings* de ArrowVortex: presets *Vortex* y *DDReam* de ArrowVortex y el de Step
  Charter, colores de fondo (las columnas del notefield), onda y filtro, con transparencia;
  luminancia uniforme o según la amplitud; forma rectificada (simétrica) o con signo; y
  suavizado de 1× a 4×. Se guardan con la vista.
- Filtro de frecuencias del waveform, en la misma ventana: pasa altos (los agudos, que marcan
  el ataque de cada golpe) o pasa bajos (bombo y bajo), con una intensidad que muestra la
  frecuencia de corte en Hz. Va encima del waveform original, con su color, o solo. Es un
  Butterworth de orden 3 como el de ArrowVortex, con la misma relación entre intensidad y
  corte; se aplica al momento y se calcula en segundo plano.
- Repetir una región en bucle para afinar la sincronía (L o *Audio → Repetir en bucle*): al
  llegar al final de la región, la música sigue desde su inicio. Repite la selección o, si no
  hay, el compás del cursor; otra vez L lo quita. Con el bucle puesto, Espacio empieza en su
  inicio si el cursor está fuera. El salto es exacto (lo hace el audio, no la pantalla) y suena
  el tick del inicio, no el del fin. La región va en filas, así sigue a las notas si cambias el
  offset o el BPM. Se marca en verde en el notefield (barras a los lados de las columnas), en
  el minimapa y en la barra de estado. `--bucle` lo pone al abrir (con `--select`, o el compás
  de `--beat`).
- Con *Propiedades de la canción* abierta, la preview de la canción (`#SAMPLESTART` /
  `#SAMPLELENGTH`) se marca en el notefield, como el *SONG PREVIEW* de ArrowVortex (que también
  se ve sólo con esa ventana abierta): franja rosada con líneas y barras punteadas (más afuera que
  las del bucle, así se ven las dos) y «Preview de la canción» junto al inicio; también en el
  minimapa. Es de toda la canción, así que se ve igual en todos los charts. Sin duración, marca
  los 12 s de StepMania, lo mismo que suena con *Escuchar*.
- *Vista → Tema*: oscuro (el de siempre), claro, el de Windows (cambia solo cuando cambias el
  de Windows), seis temas con nombre o uno personalizado. Los temas con nombre tienen su fondo,
  su superficie (ventanas y menús), su acento y su texto: cuatro oscuros (*Pizarra Ejecutiva*,
  *Bosque Nocturno*, *Grafito y Ámbar*, *Índigo Profundo*) y dos claros (*Papel Tinta*, *Arena
  Suave*), con una muestra de sus colores en el menú. El personalizado usa el color de fondo y
  el de acento que elijas en la ventana *Colores del tema*; el texto, los botones y las líneas
  se calculan del fondo. Los colores de los avisos, los errores, *sin guardar*, el snap y los
  tipos de chart tienen una versión para fondo claro. El notefield y el minimapa siguen oscuros
  con cualquier tema, como en el juego. Se recuerda; `--tema` abre con un tema (`oscuro`,
  `claro`, `windows`, `personalizado`, `pizarra`, `bosque`, `grafito`, `indigo`, `papel`,
  `arena`).
- *Vista → Tamaño de la interfaz*: agranda los menús, las ventanas, los paneles, la barra de
  estado y los mensajes, de 100 % (el de antes) a 150 %: el texto y los controles que van con él
  (botones, casillas, márgenes). Se elige entre 100, 110, 120, 130, 140 y 150 % o se escribe
  otro valor, y se recuerda. El notefield y el minimapa no cambian: para eso está el tamaño de
  las notas (Ctrl + / Ctrl −). `--interfaz N` abre con la interfaz al N %.

### Cambiado
- El panel izquierdo tiene un ancho máximo: al ensancharlo se detiene donde el notefield (con
  dos columnas de margen a cada lado, para los diamantes del snap y las cajas de tempo más
  cercanas) sigue a la vista junto al minimapa. El máximo sigue al chart (single o double), a
  la escala de las notas y al tamaño de la ventana.
- Panel izquierdo: la duración y la frecuencia del audio van en su propia fila, *Duración*,
  debajo de *Audio* (que queda sólo con el nombre del archivo). Mientras carga dice
  «Cargando…».
- Una canción sin charts muestra el notefield en modo sincronía (antes, sólo un aviso): se
  puede sincronizar con el waveform y los beats antes de crear el primer chart.
- El waveform, al acercarse, usa el audio mismo, así se ven los golpes con más detalle, y se
  dibuja de a un píxel (antes, de a dos). Sigue siendo uno solo al centro (ArrowVortex dibuja
  uno por canal).
- Las ventanas y listas sólo se recorren con la rueda si no caben en la pantalla. Antes,
  *Propiedades de la canción*, *Tempo y sincronía* y *Atajos de teclado* se quedaban en 420 px
  de alto (y *Propiedades de la canción* en el alto con que la dejaras) aunque sobrara pantalla;
  las listas desplegables (tipo de chart, dificultad, archivos, Display BPM…) se cortaban a los
  200 px y la de noteskins de *Vista → Noteskin* a los 320. Ahora miden lo que su contenido,
  hasta el alto de la pantalla. *Propiedades de la canción* ya no se cambia de tamaño a mano,
  como las demás ventanas.
- El panel izquierdo no se puede angostar más que su fila de botones más ancha (offset, BPM,
  *Mover el primer beat*, charts, *Seleccionar*, jugadores en co-op), así ningún botón pasa a
  otra línea. El mínimo crece con el tamaño de la interfaz; ensancharlo se puede igual que antes.
- El panel del minimapa tampoco se puede angostar más que el minimapa completo: antes los
  carriles se achicaban hasta la mitad (en single) o un cuarto (en double) de su ancho. El
  mínimo depende del número de columnas del chart y de si se marcan los cambios de tempo, y no
  corta las pestañas *Notas / Densidad*.
- Los paneles izquierdo y del minimapa abren en su ancho mínimo, así el notefield tiene todo el
  espacio posible, y lo siguen cuando cambia (al pasar de un single a un double, o con otro
  tamaño de la interfaz). Si ensanchas uno, queda como lo dejes hasta que lo vuelvas a angostar
  hasta el mínimo; al abrir la app vuelven al mínimo.
- *Atajos de teclado* (F1): la lista se recorre con la rueda cuando no cabe en la pantalla
  (antes se salía por abajo, sobre todo con la interfaz agrandada) y las descripciones largas
  pasan a dos líneas en vez de estirar la ventana. El editor de tempo también se recorre con la
  rueda si no cabe.
- Las ventanas con pin nunca son más angostas que su título: a 150 % el título de
  *Propiedades del chart* quedaba debajo del pin.

### Eliminado
- Editor de tempo (Shift+T): el botón *Volver al timing de la canción*, que borraba de una vez
  todos los gimmicks y cambios de tempo del chart (para quitarlos, se borran como cualquier
  cambio de tempo), y los textos de arriba sobre el timing propio del chart y sobre dónde se
  editan el offset y el BPM inicial. El panel izquierdo sigue diciendo si el chart tiene timing
  propio.

### Arreglado
- Panel izquierdo: un nombre de audio largo (o un artista, crédito o autor largo) lo
  ensanchaba más allá de su mínimo y su ancho oscilaba en cada cuadro, sin poder angostarlo.
  Ahora esas filas van en una línea y, si no caben, se cortan con «…» (al pasar el mouse se ven
  enteras).

## [0.6.0] - 2026-12-01

Edición para pump: pegar sin borrar (*Insert Paste*), cursor sin snap, recuantizar al snap sin
desfasar las notas, co-op con un solo jugador a la vista y aviso de choques entre jugadores, y
convertir entre single, half-double y double al crear un chart. Además, *Pump Co-op* de 2 a 5
jugadores con los colores de Phoenix, y el chart nuevo trae los cambios de BPM del actual (los
gimmicks, aparte).

### Agregado
- *Editar → Pegar sin borrar* (Ctrl+Shift+V), el *Insert Paste* de ArrowVortex: pega en el
  cursor sin vaciar la región, así lo pegado se suma a las notas que ya están (por ejemplo,
  agregar minas o una segunda capa de notas sobre un patrón). Si una nota pegada cae donde ya
  hay otra, la reemplaza; lo que empieza dentro de un hold pegado se borra, y un hold que llega
  a una nota pegada se recorta para terminar medio beat antes, igual que al poner notas con las
  teclas. Quedan seleccionadas sólo las notas pegadas (no las que ya estaban), y la selección
  las sigue al espejarlas o escalarlas.
- Sin snap, el *None* de ArrowVortex: va antes de 1/4 en el ciclo de ← → (y en *Vista → Snap*).
  Con él, ↑ ↓ mueven el cursor fila por fila (1/192), las notas se ponen en la fila del cursor,
  la rueda mueve el cursor libre (como en ArrowVortex, 128 píxeles por paso) y *Avanzar el cursor
  al poner una nota* no avanza. La barra de estado dice *Sin snap* y no hay diamantes del snap.
  Se recuerda al cerrar, y `--snap 0` abre sin snap.
- *Editar → Recuantizar al snap* (Ctrl+R), el *Requantize* de ArrowVortex: las notas
  seleccionadas que no caen en una línea del snap van a la más cercana **sin dejar de sonar
  en el mismo momento**. Para eso cambia el BPM en un tramo de hasta un beat alrededor de cada
  una (sin pasar las notas ni los cambios de tempo vecinos) y agrega scrolls que lo compensan,
  así en el juego las flechas se ven igual que antes. Sirve para poner notas de oído sin snap
  en un tema con tempo variable y después cuadrar la grilla con la música. A diferencia de
  ArrowVortex, no recolorea: las notas que ya están en el snap (negras o corcheas con 1/16) no
  se tocan. Una nota no se mueve si no hay una línea del snap libre entre sus vecinas o si
  tiene un stop, un label u otro cambio de tempo en su fila. Los cambios van al timing propio
  del chart y se deshacen con un solo Ctrl+Z.
- Co-op, en el panel izquierdo:
  - *Ver*: todos los jugadores o uno solo. Con uno, las notas de los demás se ven atenuadas y
    las notas nuevas van a ese jugador (`/` cambia los dos a la vez).
  - Aviso de **choques entre jugadores**: en co-op cada flecha es de un solo jugador, así que
    choca el mismo panel en la misma fila para dos jugadores, o una nota en un panel que otro
    jugador mantiene con un hold o un roll (también donde termina). Las notas que chocan se
    marcan en rojo en el chart, y ◀ ▶ llevan el cursor al choque anterior o siguiente. Las
    fakes no cuentan. Sirve para cualquier número de jugadores.
  - `--player N` abre viendo sólo al jugador N.
- Convertir entre single, half-double y double: en *Nuevo chart* (Shift+N), *Copiar las notas*
  también sirve cuando el chart actual es de otro de esos tipos, y las convierte. El chart
  original queda como estaba. Cada nota conserva su flecha (una ↙ sigue siendo ↙):
  - de un single a double, las notas van al pad que se elija (izquierdo o derecho);
  - de double a single se juntan los dos pads: si dos notas caen en la misma flecha y fila
    queda una, y un hold que pisa otra nota se recorta para terminar medio beat antes;
  - half-double son las 6 flechas del centro del double; al pasar a half-double, las esquinas de
    afuera (↙↖ de P1 y ↗↘ de P2) van a la misma flecha del otro pad.

  El mensaje dice cuántas notas se juntaron y cuántos holds se recortaron.

### Cambiado
- *Pump Couple* y *Pump Routine* dicen que son estilos de StepMania 5 (en Pump, XSanity y StepF2
  no se usan: el co-op es *Pump Co-op*) y van al final de la lista de tipos; al pasar el mouse,
  una nota explica cada uno.
- **Pump Co-op**: el double co-op de StepF2 (`pump-double-p`) se llama así, se elige con 2 a 5
  jugadores y en la lista de charts se ve como en Pump: *CO-OP x2* … *x5* (su nivel, 50 o 99,
  no es una dificultad). Un `pump-double-p` de un jugador se muestra como *Pump Double
  Performance*.
- El single co-op (`pump-single-p`) ya no se ofrece al crear un chart ni al cambiarle el tipo:
  casi no se usa. Sus charts (los Single Performance de StepF2) se siguen abriendo y guardando
  igual, como *Pump Single Performance*.
- Colores de los jugadores en co-op, como el noteskin de Phoenix: P1 rojo, P2 azul, P3
  amarillo, P4 verde y P5 rosado (antes P3 era verde, P4 amarillo y P5 morado).
- El panel muestra el nombre del tipo de chart (*Pump Co-op*, *Pump Double*…); el steps type
  (`pump-double-p`…) aparece al pasar el mouse.
- *Nuevo chart* separa el timing de los gimmicks del chart actual:
  - *Copiar el timing del chart actual (cambios de BPM)*, **activada** por defecto: el chart
    nuevo trae los cambios de BPM.
  - *Copiar los gimmicks del chart actual*, **desactivada** por defecto: stops, delays, warps,
    compases, ticks, combos, speeds, scrolls, fakes y labels. Sin marcar, quedan los de la
    canción (normalmente ninguno, porque los gimmicks van en cada chart).

  Antes había una sola casilla, desmarcada, que copiaba todo el timing con los gimmicks. Si lo
  que queda es igual al timing de la canción, el chart nuevo usa ése y no tiene timing propio.

### Arreglado
- Los charts Double Performance de StepF2 (`pump-double-p` sin `#PLAYERS` ni jugador en las
  notas) se leían como co-op de 2 jugadores: las notas nuevas se escribían como notas de P1
  (`{110}`) en vez de `1`. Ahora son de un jugador.
- En los co-op que llevan el jugador en cada nota, el panel decía *Jugadores: 2 (bloques &)*
  aunque no usan bloques `&`.

## [0.5.0] - 2026-11-30

No perder trabajo y actualizarse: autoguardado con recuperación tras un cierre inesperado,
guardado seguro, copia de los cambios si la app falla, actualizador desde GitHub, *Acerca de*
y registro de mensajes (F2). Además, el minimapa marca los cambios de tempo y de gimmicks, los
gimmicks son de cada chart, las ventanas se pueden fijar y las teclas 1–0 ponen las notas como
en ArrowVortex.

### Agregado
- Autoguardado: mientras haya cambios sin guardar, cada 2 minutos se guarda una copia aparte
  en la carpeta de datos (`%APPDATA%\Step Charter\data\autosave`), sin tocar el archivo de
  la canción. Al guardar, cerrar la canción o salir normalmente, la copia se borra. Si Step
  Charter se cierra mal (se cae, se corta la luz o se cierra a la fuerza), al abrirlo de nuevo
  ofrece *Recuperar* o *Descartar* esos cambios; al recuperarlos, Ctrl+S los guarda en el
  archivo original. El intervalo (1, 2, 5 o 10 minutos, o desactivado) se elige en
  *Archivo → Autoguardado* y se recuerda. Con varias ventanas abiertas, cada una tiene su
  copia y no se ofrece la de otra ventana que sigue abierta.
- La barra de estado dice, al pasar el mouse por *sin guardar*, hace cuánto se hizo la última
  copia automática.
- Si Step Charter falla por un error inesperado, ya no se cierra sin más: guarda al momento
  una copia de los cambios sin guardar (aunque el autoguardado esté desactivado) y muestra un
  aviso con el error. *Cerrar Step Charter* deja la copia para recuperarla al abrirlo de nuevo;
  *Seguir de todos modos* vuelve al editor. El detalle de cada error queda en
  `%APPDATA%\Step Charter\data\errores.log`.
- Opción `--simular-error` para probar ese aviso.
- *Ayuda → Acerca de Step Charter*: versión, créditos (ArrowVortex), licencia, enlace al
  repositorio y la carpeta de datos con un botón para abrirla.
- Registro de mensajes (F2 o *Ayuda → Registro de mensajes*), como el de ArrowVortex: todos
  los mensajes de la sesión con hace cuánto salieron, y *Copiar todo* para compartirlos al
  reportar un problema.
- `--dialog acerca` y `--dialog registro` abren esas ventanas al iniciar.
- Actualizador: al abrir, Step Charter consulta a GitHub la última versión publicada y, si hay
  una nueva, lo avisa en la barra de estado. *Ayuda → Buscar actualizaciones* (o el botón de
  *Acerca de*) muestra las novedades y *Descargar e instalar*: baja el `.zip` de la Release,
  comprueba su SHA-256 y reemplaza el `.exe` (el anterior queda como `step-charter.exe.old`
  hasta el siguiente arranque). *Reiniciar ahora* vuelve a abrir la app con la misma canción,
  después de preguntar si hay cambios sin guardar. La búsqueda al abrir se puede desactivar en
  *Ayuda* y se recuerda. Las compilaciones de desarrollo (`cargo build`) sólo avisan.
- `step-charter --actualizar` busca e instala la última versión sin abrir la ventana, y
  `--dialog actualizar` abre la ventana de actualizaciones al iniciar.
- Cada Release publica también el SHA-256 de su `.zip` (archivo `.sha256` y en las notas).
- El minimapa marca los cambios de tempo del chart, con los colores de sus cajas en el
  notefield:
  - a la izquierda de los carriles, cada cambio de BPM y cada stop, delay y warp;
  - a la derecha, cada cambio de speed, scroll y fake, con los tramos de scroll coloreados según
    el ratio (como la franja del notefield) y las transiciones de speed;
  - detrás de las notas, las zonas de warps y fakes (y de stops y delays en la vista por tiempo).

  Con el mouse quieto sobre una marca se ve qué cambio es y en qué compás. Se puede desactivar
  en *Vista → Marcar los cambios de BPM y de gimmicks* (junto a las opciones del minimapa) y
  funciona también en modo densidad.
- Pin en la barra de título de las ventanas (tempo, propiedades de la canción y del chart,
  nuevo chart, atajos, registro, *Acerca de*, actualizaciones, importar noteskins), como en los
  diálogos de ArrowVortex: una ventana fijada no se puede mover. El pin se recuerda, igual que
  la posición de cada ventana.
- Detalles de ArrowVortex que faltaban:
  - *Archivo → Recientes → Limpiar lista*.
  - *Vista → Restablecer el zoom y el tamaño de las notas*.
  - *Audio → Restablecer volumen y velocidad* (al 100 % y sin silencio).
  - *Vista → Mostrar notas*: ocultarlas sirve para sincronizar mirando sólo el waveform.
  - *Tempo → Abrir el editor al seleccionar una caja de tempo* (el *Selection Tempo Editor*):
    se puede desactivar y se recuerda.
  - La barra de estado muestra la posición del mouse (compás, beat y tiempo) cuando está sobre
    el notefield, y *Vista → Barra de estado* elige qué se ve. El silencio se avisa siempre.

### Cambiado
- Guardar ya no escribe directamente sobre el `.ssc`: primero escribe un archivo temporal y
  después lo pone en lugar del original. Si se corta la luz o la app se cae mientras guarda,
  el archivo queda como estaba en vez de quedar cortado.
- Nueva escala del tamaño de las notas: 1 es el tamaño que antes era 1,3, y es el tamaño al
  empezar y al restablecer (antes era 0,75). El tamaño que ya tenías guardado se convierte, así
  las notas se ven igual que antes. Va de 0,25 a 2.
- Sin menú *Chart*: repetía lo que ya está en el panel izquierdo (lista de charts, *+ Nuevo*,
  *Propiedades* y *Borrar*). El panel suma ◀ ▶ para el chart anterior y el siguiente (F5/F6),
  lo único que sólo estaba en el menú. Los atajos siguen igual.
- El timing de la canción es el de base y los gimmicks son de cada chart. ArrowVortex pone los
  gimmicks en el timing de la canción, así que llegan a todos los charts; en pump cada chart
  tiene los suyos:
  - Los cambios de tempo y gimmicks (editor de tempo, cajas de tempo, Ctrl+B, stop y stutter,
    pegar tempo, insertar o borrar beats en este chart) van siempre al chart actual. Si ese
    chart usaba el timing de la canción, se le crea uno propio (copia del de la canción) y el
    cambio queda sólo en él; Ctrl+Z lo deja como estaba. *Volver al timing de la canción*
    descarta el de un chart.
  - El **offset** y el **BPM** de la canción se editan en el panel izquierdo (con ±1 / ±10 ms
    y mover el primer beat ±½ / ±1) y se aplican a todos los charts: el offset se corre lo
    mismo en todos, y el BPM inicial cambia en los charts que empezaban con ese mismo BPM (los
    que usan otro, como un gimmick a 17,75, no se tocan). Ya no están en el editor de tempo.
  - Un chart nuevo empieza con el timing de la canción; copiar el del chart actual (con sus
    gimmicks) es una opción del diálogo, desmarcada.

### Arreglado
- En la vista de juego, el minimapa ya no se mueve ni cambia al ritmo de los gimmicks: su
  escala y su desplazamiento se fijan con la parte visible de la vista por filas, sin los
  scrolls ni speeds (el recuadro sigue mostrando lo que se ve de verdad).
- La densidad del minimapa es la misma en todas las vistas y no cambia al moverse: se mide en
  notas por segundo reales (en el tiempo, con una ventana de ±1 s) y su máximo es el de todo el
  chart. Antes se calculaba en tramos del minimapa que se corrían con la vista, y cerca de un
  warp podía dar picos falsos. Las notas dentro de warps o fakes no cuentan (no se evalúan) y,
  en la vista por filas, esas zonas quedan vacías.
- Poner notas con las teclas 1–0 ahora funciona como en ArrowVortex:
  - Los holds se hacen hacia abajo **o hacia arriba**: la nota va desde donde se apretó la
    tecla hasta donde está el cursor al soltarla. Un hold que sube hasta dentro de otro se une
    con él.
  - Una nota en medio o al final de un hold lo recorta para que termine medio beat antes (si
    no le queda largo, queda como nota simple); antes quedaba encima del hold. Un hold nuevo
    tapa las notas que empiezan dentro de él.
  - Mientras se mantiene la tecla, ir y volver con el cursor ya no borra las notas que el hold
    tapó a medio camino.
  - Apretar sobre una nota la quita; si se mueve el cursor sin soltar, pone un hold desde ahí.
  - Con la música sonando, las teclas ponen (o quitan) notas al instante en el snap más
    cercano, como en ArrowVortex; antes no hacían nada.
  - Las teclas apretadas juntas (un salto, un bracket) son un solo paso de deshacer.
  - Si se mantiene la tecla y se empieza a reproducir (Espacio), la nota ya no se cancela: el
    hold sigue creciendo con la música hasta soltar la tecla (termina en la fila del snap más
    cercana), como en ArrowVortex.
- El cursor y el minimapa podían pasar varios segundos del punto donde termina la reproducción:
  el final se redondeaba al compás siguiente, como en ArrowVortex, y con BPM lentos un compás
  dura mucho (en D5 de *Rolling Christmas*, a 17,75 BPM, la reproducción terminaba en 1:41 y el
  cursor llegaba a 1:48). Ahora el cursor, el minimapa y la reproducción usan el mismo final: lo
  más tarde entre la última nota, el último cambio de tempo y el final de la música, más 2 s.
- En *Vista*, el deslizador de la escala del minimapa decía *Escala (Ctrl+rueda)* justo encima
  del zoom, y Ctrl+rueda sobre el chart cambia el zoom. Ahora dice *Escala del minimapa* (y que
  Ctrl+rueda la cambia con el mouse sobre el minimapa), y el zoom y el tamaño de las notas dicen
  su atajo.

## [0.4.0] - 2026-11-29

Navegación y audio: ir al inicio o al final del stream (Ctrl+↑ ↓), avanzar el cursor al poner
una nota (Shift+J), snap personalizado y de 1/20 con los diamantes del snap, silenciar la
música (M), latencia de los ticks y, al deshacer o rehacer, el cursor va al cambio.

### Agregado
- Ctrl+↑ / Ctrl+↓: llevar el cursor al inicio o al final del stream en el que está (notas a
  la misma distancia, como en ArrowVortex). Repitiendo la tecla se sigue hacia los streams
  anteriores o siguientes. Los saltos y brackets cuentan como una sola nota, así no cortan el stream.
- *Editar → Avanzar el cursor al poner una nota* (Shift+J), el *jump to next note* de
  ArrowVortex: con la música en pausa, al soltar las teclas de las notas el cursor baja un
  snap, para escribir streams sin tocar las flechas. Un salto avanza una sola vez y un hold
  avanza desde su final. Viene desactivado y se recuerda entre sesiones.
- Snap de 1/20 (20avos) entre 1/16 y 1/24.
- *Vista → Snap*: elegir el snap de una lista, un snap personalizado de 4 a 192 divisiones
  por compás (28avos, 40avos…, como el *Set Snap* de ArrowVortex) y *Restablecer* (vuelve a
  1/16). Con ← →, después de 1/192 viene el personalizado, si se eligió uno. El cursor, el
  mouse y las líneas del snap respetan las divisiones que no caen justo en una fila (se
  redondean, como en ArrowVortex). El snap y el personalizado se recuerdan entre sesiones.
- Diamantes del snap a los dos lados de los receptores, como en ArrowVortex: el color y el
  número del snap actual. Van en un margen propio junto al chart, como en ArrowVortex: las
  franjas de scrolls y speeds quedan por dentro, y los números de compás y las cajas de tempo
  de los dos lados se corren hacia afuera, así nada se tapa.
- Opción `--snap N` para abrir con un snap de N divisiones por compás.
- Silenciar la música con la tecla M o *Audio → Silenciar la música*. Como en ArrowVortex,
  los ticks siguen sonando (sirve para revisar la sincronía sólo con los ticks) y cambiar el
  volumen quita el silencio. La barra de estado lo avisa.
- *Audio → Latencia de los ticks*: corre los ticks de beat y de notas de −500 a 500 ms
  respecto a la música (el `tickOffsetMs` de ArrowVortex, que allí sólo se cambia en
  `settings.txt`). El cambio se oye al momento y se recuerda entre sesiones.
- Al deshacer o rehacer un cambio de notas que no se ve en pantalla, el cursor va a esa fila
  (el *undo/redo jump* de ArrowVortex). Se puede desactivar en *Editar → Al deshacer o
  rehacer, ir al cambio*.

### Arreglado
- La ventana de atajos (F1) todavía decía que el clic en las columnas mueve el cursor. Desde
  la 0.3.0 eso lo hace el clic del medio; el clic izquierdo sólo selecciona.

## [0.3.0] - 2026-11-28

Tempo de StepMania 5 y cajas de tempo seleccionables: editar compás, ticks, combo, speed,
scroll, fakes y labels; Ctrl+B, stop y stutter; seleccionar, editar, copiar y pegar los
cambios de tempo con el mouse. El mouse funciona como en ArrowVortex y el cursor ya no pasa
del final de la canción.

### Agregado
- Editor de tempo: sección *StepMania 5* para editar en el cursor compás, ticks, combo,
  speed (factor, duración y unidad), scroll, fakes y labels.
- Ctrl+B: cambio de BPM límite con el mismo valor (en el cursor o en los extremos de la
  selección), para ajustar el tempo sólo en esa zona sin alterar la sincronía.
- *Tempo → Convertir la selección en stop / en stutter* (el stutter no desfasa lo que sigue).
- *Tempo → Copiar tempo de la selección / Pegar tempo en el cursor*.
- Cajas de tempo seleccionables en el notefield: un clic abre a su lado un editor con el
  valor, el beat (para mover la caja), *Ir* y *Borrar*; Shift+clic suma o quita cajas, y el
  rectángulo del mouse las selecciona junto con las notas. Ctrl+C / Ctrl+X / Ctrl+V y Supr
  funcionan con ellas (solas o con notas, también entre ventanas).
- *Editar → Seleccionar cambios de tempo* por tipo (dentro de la región o en todo el chart) y
  Ctrl+Shift+A para seleccionar todas las notas y todos los cambios de tempo.
- Ayuda al pasar el mouse por una caja de tempo: tipo, valor, beat y explicación.
- Opción `--select-tempo tipo|todos` para abrir con cambios de tempo seleccionados.

### Cambiado
- En el editor de tempo, poner en 0 un stop, delay, warp o fake (o vaciar un label) quita el
  segmento en vez de dejarlo con valor 0.
- El primer BPM de la canción ya no se puede borrar aunque haya otros (antes sí, si no era
  el único).
- Arrastrar un rectángulo que sólo pasa por fuera de las columnas ya no selecciona notas de
  la columna más cercana.
- Como en ArrowVortex, el clic izquierdo en el chart ya no mueve el cursor: sólo quita la
  selección (o, con Shift, selecciona desde el cursor hasta ahí). El cursor se lleva a una
  fila con el clic del medio (la rueda).
- Como en ArrowVortex, al seleccionar con el rectángulo del mouse se marcan sólo las notas y
  las cajas de tempo, sin el recuadro de fondo de la región (antes, mientras se arrastraba, se
  veían los dos rectángulos). Si el rectángulo no agarra nada, se quita la selección. Las
  regiones elegidas con Tab, Shift+clic, Ctrl+A o Shift+Inicio/Fin siguen mostrando su
  recuadro.

### Arreglado
- Al copiar notas seleccionadas con el rectángulo del mouse y pegarlas, quedaban corridas la
  distancia entre el borde del rectángulo y la primera nota. Ahora, al soltar, la selección se
  ajusta a las notas que agarró y al pegar la primera queda en el cursor, como en
  ArrowVortex. Si el rectángulo sólo agarró cajas de tempo, al pegarlas ya no se borran notas.
- Arrastrando en el minimapa hasta el tope o hasta el fondo, el cursor no llegaba al beat 0 ni
  al final del chart (quedaba unos beats antes).
- El cursor se podía seguir bajando en el chart después del final de la canción. Ahora llega
  hasta la última nota, el último cambio de tempo o el final de la música (lo más lejano),
  más un margen hasta el compás siguiente, como en ArrowVortex. El minimapa termina en el
  mismo lugar y la reproducción se detiene ahí.

## [0.2.0] - 2026-11-27

Edición de notas: convertir tipos, escalar, cambiar de lado, cambiar de jugador e insertar o
borrar beats.

### Agregado
- *Editar → Convertir*: notas ↔ minas, fakes y lifts, holds → pasos o minas y holds ↔ rolls
  (tecla º, bajo Esc). Los tokens de StepF2 se actualizan; de fake a nota se conserva el hold.
- *Editar → Escalar*: 2:1, 3:2 y 4:3 (expandir) y 1:2, 2:3 y 3:4 (comprimir), respecto a la
  primera nota de la selección.
- *Editar → Cambiar de lado*: pasa las notas a la otra mitad del pad sin espejarlas (en double,
  del pad de P1 al de P2).
- En co-op, `/` con notas seleccionadas las pasa al jugador siguiente.
- Editor de tempo: insertar o borrar beats en el cursor, en este chart o en todos, moviendo
  notas y cambios de tempo.

### Arreglado
- El `.exe` trae el ícono de Step Charter (antes el Explorador mostraba el genérico de
  Windows) y el Administrador de tareas lo muestra como "Step Charter".

## [0.1.0] - 2026-11-27

Primera versión pública.

### Archivos y charts
- Abrir `.ssc` y `.sm` (incluido el split timing) y guardar `.ssc` sin pérdidas: se conservan
  los tags desconocidos y el texto de los charts sin editar; `.bak` del original la primera vez.
- Simfile nuevo desde un audio, nuevo chart, borrar chart, propiedades del chart y de la
  canción (textos, archivos, Display BPM, preview y demás tags), archivos recientes y aviso de
  cambios sin guardar.
- Estilos pump single, half-double, double, couple y routine, co-op de StepF2
  (`pump-single-p` / `pump-double-p` con `#PLAYERS`) y estilos dance.
- Notas de StepF2/StepP1 (`{110}`, `{2m8}`, `{2|n|1|0}`) y bloques por jugador.

### Vista
- Vista por tiempo, por filas y vista de juego con `#SCROLLS` y `#SPEEDS` como en StepMania 5.
- Zonas de gimmicks (warps, fakes, stops, delays, speeds y scrolls), minimapa de notas o
  densidad, waveform, fondo de la canción, reverse y receptores animados con el beat.
- Noteskin pump de ArrowVortex integrado, uno vectorial e importación de los noteskins del
  simulador instalado (XSanity, StepF2/P1, StepMania, ITGmania, OutFox).

### Edición
- Poner y quitar notas, holds, rolls y minas con el teclado; deshacer y rehacer.
- Selección por región y por tipo de nota, cuantización o jugador; copiar, cortar, pegar,
  borrar y espejos horizontal, vertical y completo.
- Editor de tempo: offset, BPM inicial, BPM, stops, delays, warps y scrolls, lista de
  segmentos y timing propio por chart.

### Audio y herramientas
- Reproducción sincronizada de mp3, ogg, wav y flac con volumen, velocidad y ticks.
- Verificador de biblioteca (`--check`) y opciones de línea de comandos.

[Sin publicar]: https://github.com/holivares03/step-charter-rs/compare/v0.8.0...HEAD
[0.8.0]: https://github.com/holivares03/step-charter-rs/compare/v0.7.0...v0.8.0
[0.7.0]: https://github.com/holivares03/step-charter-rs/compare/v0.6.0...v0.7.0
[0.6.0]: https://github.com/holivares03/step-charter-rs/compare/v0.5.0...v0.6.0
[0.5.0]: https://github.com/holivares03/step-charter-rs/compare/v0.4.0...v0.5.0
[0.4.0]: https://github.com/holivares03/step-charter-rs/compare/v0.3.0...v0.4.0
[0.3.0]: https://github.com/holivares03/step-charter-rs/compare/v0.2.0...v0.3.0
[0.2.0]: https://github.com/holivares03/step-charter-rs/compare/v0.1.0...v0.2.0
[0.1.0]: https://github.com/holivares03/step-charter-rs/releases/tag/v0.1.0
