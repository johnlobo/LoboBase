# Panel unificado sobre Rauthy y PocketBase

Estado: propuesta, pendiente de aprobación. No autoriza cambios en producción.
Fecha: 2026-12-16.
Relación con la v2: es una alternativa de menor alcance, no un paso previo obligatorio. Ver
[lobobase-v2.md](lobobase-v2.md) y [lobobase-v2-plan.md](lobobase-v2-plan.md).

## Por qué

Tres quejas concretas del operador:

1. Hay un usuario administrador en Rauthy y otro (superusuario) en cada PocketBase.
2. Configurar un mismo proyecto obliga a saltar entre aplicaciones.
3. Se administran tres sitios: el panel, `auth.DOMINIO` y `APP.apps.DOMINIO/_/`.

Las tres están en el plano de administración. No exigen sustituir Rauthy ni PocketBase, y el panel
ya tiene casi todo lo necesario. Objetivo: que **todo el ciclo de vida de una app se administre
desde el detalle de la app en el panel**, con una sola identidad (la del panel, vía Rauthy).

Fuera de alcance: servidor OIDC propio, motor de datos propio, eliminar el socket de Docker, tiempo
real propio, MFA propio. Eso sigue siendo la v2; se decide después, con datos de uso.

## Estado actual (leído del código)

| Pieza | Qué hace hoy | Fichero |
|---|---|---|
| Login del panel | OIDC contra Rauthy, sesión en memoria, administradores en `PANEL_ADMINS` | `panel/src/auth.rs` |
| Rauthy desde el panel | Cliente HTTP con la API key `panel$…`: crea, edita y borra clientes OIDC | `panel/src/create.rs` (`rauthy()`) |
| PocketBase desde el panel | Superusuario temporal por operación (`docker exec … superuser upsert`), borrado al terminar, con diario de recuperación | `panel/src/pb.rs` (`with_session`) |
| API de gestión por app | Clave por app: `GET /app`, `GET/PUT /schema`, `PUT /redirect-uris`, `PUT /group` | `panel/src/api.rs` |
| Detalle de app | Solo dos secciones: Conexión y Claves y acceso. Enlaces externos a `/_/` de PocketBase y al admin de Rauthy | `panel/src/views.rs` |

Dos hallazgos que condicionan el plan:

- **La API key de Rauthy del panel solo tiene derechos sobre `Clients` (CRUD) y `Secrets` (update)**
  (`setup.py`, líneas 32-34). Para gestionar usuarios y grupos hay que ampliarla, y la clave se fija
  en el primer arranque (`BOOTSTRAP_API_KEY`). Ampliarla es el primer bloqueo (fase 0).
- **`with_session` hace un `docker exec` por operación.** Es correcto y seguro para configurar, pero
  caro para navegar registros (varias peticiones por pantalla). Hay que reutilizar una sesión
  por petición del navegador (fase 3).

## Principios

- Una sola puerta: el administrador entra al panel con Rauthy. Nunca se le muestra ni se le pide
  un superusuario de PocketBase; el panel lo crea y lo borra internamente, como ya hace.
- El detalle de app se organiza en pestañas. Cada pestaña es independiente y se entrega por separado.
- Todo lo que cambia estado conserva lo que ya existe: sesión del panel, CSRF, comprobación de
  origen y confirmación de acciones destructivas (`main.rs`, `key_form_error`).
- El panel nunca guarda ni muestra secretos de usuarios. Las contraseñas se gestionan con los flujos
  de Rauthy (invitación y restablecimiento por correo), no se fijan desde el panel.
- Los enlaces a `auth.` y a `/_/` dejan de estar en la interfaz principal. Se mantienen en una
  sección «Avanzado» para depuración, hasta que el panel cubra el caso.
- Se evita acoplar la interfaz a rarezas de PocketBase: el panel traduce a un modelo propio
  mínimo (colección, campo, registro, usuario, grupo). Ese modelo es la base para una futura v2.

## Pestañas del detalle de app

Orden de entrega según el dolor que resuelven. Las dos existentes pasan a ser pestañas.

| # | Pestaña | Resuelve | Rauthy | PocketBase | Esfuerzo |
|---|---|---|---|---|---|
| 0 | **Conexión** y **Claves** (existen) | — | — | — | Convertir a pestañas |
| 1 | **Acceso** | Quejas 1 y 3 | Leer y asignar usuarios del grupo de la app | — | Medio |
| 2 | **Usuarios** | Quejas 1, 2 y 3 | Listar, invitar, desactivar, grupos | Usuarios que ya han entrado (colección `users`) | Medio-alto |
| 3 | **Colecciones** | Queja 2 y 3 | — | Listar y editar esquema (ya existe `GET/PUT /schema`) | Medio |
| 4 | **Registros** | Queja 3 | — | Listar, ver, crear, editar y borrar | Medio-alto |
| 5 | **Actividad** | Operación | Sesiones y eventos recientes | Registro del panel | Bajo-medio |
| 6 | **Avanzado** | Transición | Enlaces a las UIs nativas | Enlace a `/_/` | Bajo |

### 1. Acceso

Resuelve el hueco que hoy no cubre `lobo.py grupo`, que no comprueba que el usuario tenga el grupo.

- Muestra el grupo exigido por la app (campo `group` del cliente) y quién pertenece a él.
- Añadir o quitar un usuario del grupo con un clic, y avisar si el grupo no existe.
- Editar los retornos del cliente OIDC con validación existente (`validate_redirects`), y mostrar
  la lista actual antes de sustituirla (hoy es una trampa conocida: `lobo.py retornos` sustituye).
- Aviso visible si la app no tiene grupo: cualquier usuario de Rauthy puede entrar.

Requiere en Rauthy: lectura de `Groups` y `Users`, y actualización de `Users` para asignar grupos.

### 2. Usuarios

- Lista unificada: usuarios del directorio de Rauthy con su pertenencia a esta app y la última vez
  que entraron en la app (dato de PocketBase `users`).
- Invitar por email: crea el usuario en Rauthy y envía su correo de alta. Requiere SMTP configurado
  en Rauthy; si no lo está, la pestaña avisa y ofrece solo asignar usuarios existentes.
- Desactivar o reactivar una cuenta. Borrar usuarios queda como acción confirmada y separada.
- Mostrar qué usuarios de PocketBase no tienen ya cuenta o acceso en Rauthy (registros huérfanos).

Decisión abierta: el alcance de «usuario» es global (Rauthy) y no por app. La pestaña lo dice
claramente: desactivar a alguien afecta a todas las apps. Es la limitación que la v2 resolvería con
membresías, y se documenta como tal.

### 3. Colecciones

- Lista de colecciones con campos y reglas de acceso, apoyada en la exportación existente.
- Editor de esquema en JSON con validación previa (reutiliza `schema::validate` y
  `pending_imports`) y vista de avisos, en especial las reglas `""` que abren datos a internet.
- Plan previo de cambios antes de aplicar: qué se añade, qué se omite. Se importa con
  `deleteMissing=false`, igual que la API.
- Un editor de formulario por campos queda como mejora posterior; el JSON ya cubre el caso de uso
  con IA descrito en `datos-con-ia.md`.

### 4. Registros

- Tabla paginada por colección con orden y búsqueda simple. Ver, crear, editar y borrar un registro.
- Edición con formulario generado desde los campos; JSON crudo como alternativa.
- Los ficheros se listan y se descargan, no se editan en la primera entrega.
- Límite de filas por página y de tamaño de registro, para que el panel no sea un volcado de datos.
- Todo cambio de datos desde el panel queda en Actividad con usuario, colección y acción.

Aquí `with_session` es el cuello de botella: ver fase 3.

### 5. Actividad

- Registro de acciones del panel (quién, qué, en qué app): altas, claves, esquema, accesos y datos.
- Eventos recientes de login de Rauthy filtrados por el cliente de la app, si la API los permite.
- Almacenamiento en un fichero de registro con rotación en `panel-data`; no se guardan contenidos
  ni secretos.

### 6. Avanzado

- Enlaces a `/_/` y al admin de Rauthy, con una nota de que son para depuración.
- Se puede ocultar por configuración cuando el panel cubra el flujo habitual.

## Fases

Cada fase se publica por separado y deja el panel utilizable.

### Fase 0. Preparación (bloqueos)

- Ampliar la API key de Rauthy del panel con los derechos necesarios sobre `Users` y `Groups`.
  Comprobar si Rauthy 0.38.3 permite editar la clave desde su administración o si exige generar
  una nueva en `BOOTSTRAP_API_KEY` y reiniciar. Dejar el procedimiento escrito en `docs/`.
- Actualizar `setup.py` para que los despliegues nuevos la creen ya con esos derechos.
- Verificar en la documentación de la API de Rauthy 0.38.3 las rutas y cuerpos exactos de usuarios,
  grupos e invitaciones. Este plan no los fija porque no se han comprobado.
- Confirmar si Rauthy tiene SMTP configurado en el servidor.
- Criterio de salida: una llamada de prueba desde el panel lista usuarios y grupos de Rauthy.

### Fase 1. Estructura de pestañas y Acceso

Estado (2026-12-16): código hecho en la rama `feat/panel-unificado`, sin desplegar. Pestañas Conexión, Acceso y Avanzado. Los cambios de grupo usan `PATCH /users/{id}` de Rauthy en lugar del `PUT` completo. Pendiente: probar `PATCH` y las acciones de escritura contra un Rauthy de ensayo o con un usuario de prueba, y publicar la Release.

- Convertir `app_detail` en una página con pestañas por URL (`/apps/{name}/acceso`, etc.) para que
  se puedan enlazar y para evitar un fichero de vista gigante (`views.rs` ya tiene una línea larga).
- Implementar Acceso y Avanzado.
- Pruebas: grupo inexistente, usuario ya en el grupo, retornos con valores no válidos, CSRF, origen
  cruzado y sesión caducada.
- Criterio de salida: dejar de usar `lobo.py grupo` y `lobo.py retornos` para el día a día.

### Fase 2. Usuarios

Estado (2026-12-16): código hecho en `feat/panel-unificado`, sin desplegar. Pestaña Usuarios con listado de todos los usuarios de Rauthy (estado, acceso a la app, último acceso), invitación por correo y desactivar/reactivar. Decisiones:

- **El vínculo con los usuarios de PocketBase se aplaza a la fase 3.** Leerlos exige un superusuario temporal (`docker exec`) en cada carga de página, y una página que lee no debe tener efectos. La sesión reutilizable de la fase 3 lo resuelve.
- Invitar crea la cuenta **sin roles**, en español y, si la app tiene grupo y se marca la casilla, dentro de ese grupo (el que se llama igual que el prefijo, o el primero que lo cumple).
- No se puede desactivar a administradores de Rauthy (`rauthy_admin`) ni la cuenta con la que se entra en el panel.
- Un correo duplicado devuelve `406` con `UNIQUE constraint on: 'email'` (comprobado en Rauthy 0.38.3), no un 400.
- Sin reenvío de invitación ni borrado de usuarios: la clave del panel no tiene `Users: delete` y se mantiene así.
- Los mensajes de éxito salen en verde y los de error en rojo en todas las pestañas.

- Listado, invitación, desactivación y vínculo con registros de PocketBase.
- Pruebas: invitar a un email existente, a uno nuevo, con y sin SMTP, desactivar a alguien con sesión
  abierta en una app.
- Criterio de salida: dar de alta a un usuario nuevo en una app sin abrir la administración de Rauthy.

### Fase 3. Sesión de PocketBase reutilizable

Estado (2026-12-16): hecho en `feat/panel-unificado`, sin desplegar.

- Una sesión por app (superusuario temporal más token), reutilizada entre peticiones del panel. Se cierra a los 45 s sin uso, a los 5 minutos de vida, si falla una operación o si la app se ha recreado. Un hilo la revisa cada 10 s.
- Mientras vive sigue apuntada en el diario (`gestion.json`, `pending`): si el panel cae, `recover` la borra al arrancar. `recover` ignora las sesiones vivas del pool.
- Las peticiones del panel toman el candado de gestión (`cfg.lock`) antes que el de la sesión; el reaper, igual. **Quien use `pb::app_users` no puede tener ya el candado**: no es reentrante (un bloqueo así se encontró y corrigió en el camino de error de Usuarios).
- La API de gestión por clave (`/api/v1`) **no cambia**: sigue creando y borrando su superusuario en cada operación, como dice `docs/api.md`.
- Primer consumidor: la pestaña Usuarios muestra si cada usuario ha entrado en la app y lista las cuentas de la app sin cuenta activa o sin acceso en Rauthy (máximo 50 filas, hasta 1.000 cuentas leídas).
- Abrir Usuarios puede crear un superusuario temporal en la app (se borra solo a los 45 s sin uso). Es una lectura con un efecto lateral acotado.

Pruebas hechas: 12 tests unitarios del pool con un doble en memoria; en el entorno de ensayo, con un navegador: reutilización de sesión (una sola entrada en el diario tras varias cargas y dos pestañas a la vez), cierre por inactividad, `SIGKILL` del panel con sesión abierta y limpieza al arrancar, camino de error sin bloqueo, y 450 cuentas en la app (cargas de 200 a 900 ms).

No probado: el criterio de «1.000 registros de una colección» es de la fase 5 (Registros), que es quien lee registros; aquí solo se leen cuentas.

Prerrequisito de Colecciones y Registros.

- Sustituir el `docker exec` por operación por una sesión con vida corta por app, creada al abrir una
  pestaña y borrada al terminar o por inactividad, manteniendo el diario de recuperación existente.
- Pruebas: caída del panel con sesión abierta (el superusuario temporal se limpia al arrancar),
  dos pestañas a la vez, app borrada con sesión abierta.
- Criterio de salida: abrir una colección de 1.000 registros tarda lo mismo que en la UI nativa, en
  orden de magnitud, y no deja superusuarios temporales tras reiniciar.

### Fase 4. Colecciones

Estado (2026-12-16): hecho en `feat/panel-unificado`, sin desplegar.

- Pestaña Colecciones: tabla con las colecciones propias de la app (sin las de sistema ni `users`) y sus cinco reglas de acceso, con `pública` (`""`) en rojo, y un editor del esquema en JSON.
- **Ver plan** no aplica nada: calcula colecciones nuevas, campos nuevos o modificados y cambios de reglas (de `bloqueada`, `pública` o filtro a otro). **Aplicar** valida y importa con `deleteMissing=false`: no se borra ninguna colección ni campo.
- Reutiliza `schema::validate` y `schema::pending_imports`. La importación se extrajo a `pb::import_schema`, compartida con la API de gestión, que mantiene sus mensajes y su comportamiento.
- Un esquema rechazado (JSON roto, nombre `users`, etc.) es un error del usuario y no cierra la sesión de PocketBase; solo se cierra ante fallos del servicio.
- Si la app no tiene colecciones, el editor ofrece una de ejemplo (`notas`, con todas las reglas bloqueadas).
- Aviso verde tras aplicar; si quedan reglas públicas, el aviso lo recuerda.

Pruebas hechas: 9 tests del plan y de la vista (escapado de nombres y filtros incluido); en el ensayo con navegador, 15 comprobaciones: ver el plan no aplica nada, aplicar, modificar con campo nuevo y regla `pública → bloqueada`, JSON roto, esquema no permitido, y «Sin cambios».

Fuera de alcance: editor por formulario (el JSON cubre el uso con IA descrito en `datos-con-ia.md`), borrar colecciones o campos desde el panel, y mostrar el plan de vistas (`view`) con su consulta.

- Listado, editor JSON con plan previo y avisos de reglas abiertas.
- Pruebas: los casos de `docs/api.md` ya cubiertos por `schema.rs`, más la vista previa del plan.

### Fase 5. Registros

Estado (2026-12-17): hecho en `feat/panel-unificado`, sin desplegar.

Decisión tomada al implementarla (la «decisión abierta» 4 del plan): **ver, crear, editar y borrar**, no solo lectura. Se revisa si algún día hay administradores con alcance limitado.

- Pestaña Registros: selector de colecciones, tabla paginada (25 por página, más reciente primero si la colección tiene `created`), búsqueda simple sobre los campos de texto (`id` incluido), formulario de alta y edición generado desde los campos, y confirmación de borrado.
- Solo las colecciones `base` se editan; `view` y `auth` son de solo lectura, y las de sistema y `users` no se muestran (404).
- El formulario solo envía campos editables del esquema (`text`, `email`, `url`, `editor`, `number`, `bool`, `date`, `select`, `relation`, `json`, `geoPoint`). No se puede fijar `id`, ni campos del sistema, ocultos, de contraseña ni de archivo, aunque se manipule la petición.
- Edición simultánea: si la colección tiene `updated`, el formulario lleva la fecha vista y se rechaza guardar si cambió (no se pisan cambios). Sin `updated`, gana la última escritura.
- Los rechazos de PocketBase (campo obligatorio, valor no válido) salen en rojo con el nombre del campo y se conserva lo escrito. No cierran la sesión de PocketBase.
- Cada alta, edición y borrado queda en el log del panel (`accion=registro-…`, colección, id y administrador; sin contenidos).
- Aviso fijo: el panel actúa como superusuario y las reglas de acceso de la colección no se aplican.

Pruebas hechas: 15 tests de la lógica de formularios, filtros y valores, y 5 de las pantallas; en el ensayo con navegador, 30 comprobaciones: crear, error de validación, XSS en tabla, paginación de 28 registros, búsqueda con comillas y barras, editar, edición simultánea desde dos pestañas, borrar, vista de solo lectura, POST sin CSRF y desde otro origen, alta con `id` y `created` falsificados, colección inexistente, id con barras y `users`.

Fuera de alcance: subir y descargar archivos, editar campos `file` y `password`, orden por columnas, filtros por campo, y borrado o edición en bloque. Los booleanos se muestran como `true`/`false`.

- Tabla, formulario, edición y borrado, con límites y registro de actividad.
- Pruebas: campos de relación, de fichero y JSON, concurrencia (dos ediciones del mismo registro),
  registros de gran tamaño, reglas de colección que el panel no debe saltarse sin avisar.

### Fase 6. Actividad y cierre

Estado (2026-12-17): hecho en `feat/panel-unificado`, sin desplegar.

- Pestaña **Actividad**: últimas 100 acciones de la app (fecha UTC, administrador, acción, sobre qué, resultado). Fichero `actividad.jsonl` en el volumen del panel, modo 0600, rotado a 1 MiB con un fichero anterior conservado. Lo que antes iba solo a `eprintln!` ahora pasa por `activity::Log::record`, que escribe el fichero y mantiene la línea de log del servicio.
- Se registran: crear y borrar app, claves, Acceso, Usuarios, aplicar esquema y registros; la API de gestión consta como «clave de gestión». Ver el plan de un esquema no se registra, porque no cambia nada.
- No se guardan contenidos de registros, contraseñas ni claves. Sí el correo de la persona invitada, que es lo que se quiere saber.
- `PANEL_HIDE_NATIVE=1` oculta los enlaces a PocketBase y Rauthy y la pestaña Avanzado (que responde 404). No es una medida de seguridad.
- Documentación actualizada: `manual.md`, `nueva-app.md`, `integracion.md`.
- Pruebas: 8 de `activity.rs` (orden, filtro por app, una línea por entrada, recorte, líneas corruptas, rotación, permisos) y, con navegador, la pestaña con una acción correcta y una fallida y el modo oculto.
- Límite conocido: el registro cubre lo hecho por el panel; lo que se haga entrando directamente en Rauthy o PocketBase no consta.

- Registro de actividad, ocultar enlaces nativos por configuración y actualizar `manual.md`,
  `nueva-app.md` e `integracion.md`.
- Criterio de salida: el flujo completo «crear app → dar acceso a un usuario → definir colecciones →
  ver datos» se hace sin salir del panel.

## Riesgos

| Riesgo | Mitigación |
|---|---|
| Ampliar la API key de Rauthy aumenta el daño si el panel se compromete (ya equivale a root por el socket de Docker) | Derechos mínimos por recurso, sin `Delete` de usuarios en la primera entrega; registrar el cambio de seguridad |
| La API de Rauthy cambia entre versiones | Versión fijada (0.38.3); capa fina `rauthy.rs` con una sola función por operación y pruebas de integración |
| El panel pasa a ser un punto único de acceso a todos los datos | Sesión con passkey en producción (ya existe), registro de actividad, límites por página y de tamaño |
| Lo que el panel ofrece de PocketBase crece sin control | Modelo propio mínimo y lista explícita de lo soportado; lo demás sigue en «Avanzado» |
| El usuario «global» de Rauthy no distingue apps | Documentado en la pestaña Usuarios; es la motivación de las membresías de la v2 |
| Se invierte en un panel que luego la v2 reemplaza | El modelo propio (usuario, grupo, colección, registro) y las pestañas son las mismas que la v2 define; la interfaz se reutiliza |

## Decisiones abiertas

1. Si el entorno de producción tiene SMTP en Rauthy (condiciona Invitar).
2. Si las claves de gestión por app (`lobo.py`) deben ofrecer también usuarios y registros o se
   quedan en esquema, retornos y grupo.
3. Quién puede ver registros: hoy cualquier administrador de `PANEL_ADMINS` vería los datos de todas
   las apps. Si algún día hay administradores con alcance limitado, hay que añadir permisos por app.
4. Si Registros debe ser de solo lectura en la primera entrega.
5. Cuándo se revisa la v2: propuesta, tras la fase 6, con el uso real delante.

## Pruebas comunes

- Pruebas unitarias en Rust para validación y CSRF, como las existentes en `main.rs`.
- `tests/integration.py` ampliado: usuarios, grupos, registros y esquema contra un entorno de
  ensayo (`compose.ensayo.yaml`).
- Cada fase se prueba antes en `local/` y en el entorno de ensayo. Producción solo se toca mediante
  una Release, como describe el README.

## Qué se reutiliza si más adelante se hace la v2

- Las pestañas del detalle de app (Usuarios y roles, Colecciones, Archivos, Conexión, Actividad)
  coinciden con las del diseño v2.
- El modelo propio de usuario, grupo, colección y registro.
- El registro de actividad.
- Lo que se descartaría: la capa que habla con Rauthy y con PocketBase.

## Anexo: alta con contraseña inicial (2026-12-17)

Pedido tras publicar la v1.2.0. En Rauthy 0.38.3 `POST /users` **no acepta contraseña** (`NewUserRequest` no tiene el campo; lo ignora sin error). Lo que sí funciona, comprobado en el Rauthy local, es crear la cuenta y después `PUT /users/{id}` con `password`, que exige también `given_name` y `family_name`. La cuenta pasa a `account_type: password`, entra por el login normal y Rauthy le pone caducidad de 180 días. El correo sigue sin verificar.

- El panel genera la contraseña (16 caracteres sin ambiguos, con guiones, sorteo sin sesgo) y la muestra una vez en una página `no-store`. No va en la URL, ni en logs, ni en Actividad (se anota `usuarios-create` con el correo).
- Límite: `POST /users` ya envía el aviso de alta de Rauthy; no se puede evitar desde la API. Con SMTP activo la persona lo recibe igualmente.
- No se ha podido comprobar contra el SMTP real; el entorno local no tiene.

## Anexo: crear grupos desde Acceso (2026-12-17)

Hueco detectado tras la v1.2.1: una app nueva obligaba a crear su grupo en Rauthy. Se decidió en la fase 0 pedir solo `Groups: read` (mínimo privilegio) y no se señaló la consecuencia. Ahora Acceso tiene **Crear grupo** (`POST /groups`), con casilla para dejarlo como grupo exigido. Requiere `Groups: read, create` en la clave del panel (ampliada por el administrador).

- Nombre validado como Rauthy documenta (`^[a-z0-9-_/,:*]{2,64}$`), con validación propia: la de prefijos admitía mayúsculas y espacios, y Rauthy **sí acepta** crear un grupo con espacios.
- No se ofrece borrar grupos: podría dejar a usuarios sin acceso por un descuido.
- Sigue pendiente (no pedido): crear el grupo automáticamente al crear la app.
