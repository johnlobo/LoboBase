# Plan de ejecución de LoboBase v2

Fecha: 2026-12-16.
Estado: plan propuesto; las fases y pruebas descritas todavía no se han ejecutado.
Base: [diseño de LoboBase v2](lobobase-v2.md).

## Resultado esperado

Un único servicio de LoboBase con panel, usuarios globales, acceso por aplicación, SSO mediante OAuth2/OpenID Connect, colecciones con API automática y archivos privados. Authelia seguirá siendo el acceso perimetral independiente. MFA propio se incorporará en una entrega posterior.

La primera entrega se probará con aplicaciones nuevas. Las aplicaciones actuales seguirán usando v1 hasta que exista un procedimiento específico de migración, verificación y vuelta atrás. La compatibilidad con las APIs de Rauthy, PocketBase o Firebase no condicionará los contratos nuevos.

## Secuencia y dependencias

| Fase | Entrega | Depende de | Evidencia para avanzar |
| --- | --- | --- | --- |
| 0 | Viabilidad, alcance y contratos iniciales | Diseño | Pruebas de OIDC y SQLite, decisiones documentadas |
| 1 | Servicio base y almacenamiento | 0 | Arranque, aislamiento físico y recuperación de fallos |
| 2 | Usuarios y ciclo de cuenta | 1 | Invitación, verificación, recuperación y sesiones probadas |
| 3 | Aplicaciones, membresías y permisos | 2 | Matriz de autorización sin accesos cruzados |
| 4 | Servidor OIDC y SSO | 3 | Dos clientes independientes y pruebas negativas de protocolo |
| 5 | Colecciones y evolución de esquemas | 3 | Cambios de esquema recuperables con datos existentes |
| 6 | API de registros y autorización de datos | 4 y 5 | CRUD, filtros, concurrencia y aislamiento comprobados |
| 7 | Archivos privados | 6 | Permisos, integridad y limpieza tras interrupciones |
| 8 | Panel unificado | 4 a 7 | Recorridos completos por navegador |
| 9 | Copias, restauración y operación | 7 y 8 | Recuperación en un entorno limpio |
| 10 | Validación integral y release candidata | 9 | CI, seguridad, carga y topología Authelia aceptadas |
| 11 | Piloto con una aplicación nueva | 10 | Uso sostenido, restauración y actualización ensayadas |
| 12 | Migración de aplicaciones existentes | 11 | Ensayo por aplicación y reconciliación de datos |

Identidad y datos se encuentran en la fase 6. El trabajo inicial de esquemas puede avanzar tras la fase 3, pero no se publicará una API de datos sin autorización. El panel se construirá a partir de los contratos de las APIs; no contendrá una segunda implementación de permisos.

Las puertas de avance son comprobaciones técnicas y revisión de evidencia. No requieren una aprobación manual para cada tarea reversible. Publicar una release de desarrollo no equivaldrá a desplegar sobre producción.

## Organización de implementación propuesta

Se conservará `panel/` para v1 y se desarrollará v2 en `v2/`, con su propio workspace Rust, pruebas y configuración. No se modificarán los volúmenes o rutas del despliegue actual.

| Ruta propuesta | Responsabilidad |
| --- | --- |
| `v2/crates/server/` | Configuración, HTTP, panel y composición de módulos |
| `v2/crates/core/` | Identificadores, errores y reglas compartidas sin HTTP |
| `v2/crates/storage/` | Bases, migraciones y acceso acotado al sistema de archivos |
| `v2/crates/identity/` | Usuarios, credenciales, sesiones y clientes OIDC |
| `v2/crates/access/` | Membresías, roles y decisiones de autorización |
| `v2/crates/data/` | Esquemas, registros, filtros y políticas de colección |
| `v2/crates/files/` | Subidas, metadatos y descargas privadas |
| `v2/crates/operations/` | Copias, restauración y tareas de recuperación |
| `v2/tests/` | Integración HTTP, navegador, protocolo y fallos inducidos |
| `v2/api/` | Contratos OpenAPI y ejemplos de solicitudes |
| `v2/examples/` | Cliente web público y aplicación con backend confidencial |
| `v2/deploy/` | Contenedor y configuración de ensayo con Authelia/proxy |

Estos nombres son un mapa de responsabilidades. Se evitarán servicios y dependencias adicionales sin una necesidad demostrada. La selección de bibliotecas y la división exacta de crates se cerrarán en la fase 0.

## Reglas comunes de verificación

Cada fase entregará código, pruebas relevantes, documentación del contrato que modifica y una evidencia reproducible con commit, entorno, comandos, resultados y limitaciones. Los registros de evidencia no incluirán secretos ni datos personales reales.

Habrá cuatro niveles:

1. Unitarias para decisiones de negocio, validaciones y traducción de políticas.
2. Integración con SQLite, HTTP, archivos y SMTP de prueba reales.
3. Recorridos de navegador para login, panel y SSO.
4. Fallos inducidos, protocolo y carga para las propiedades que las pruebas normales no demuestran.

Se usará reloj controlable para caducidad; se probarán también tiempos reales en recorridos completos. Los datos serán sintéticos y los entornos temporales. Las pruebas destructivas rechazarán destinos no identificados como prueba.

La matriz mínima incluye dos aplicaciones A/B y estos actores: administrador global, administrador de A, usuario solo de A, usuario de A y B con roles distintos, usuario sin membresía, usuario desactivado, principal de servicio de A y petición anónima. Cada operación nueva se verificará con los actores que correspondan.

No se avanzará con fallos de aislamiento, recuperación de credenciales, validación de tokens, integridad o restauración pendientes. Una prueba fallida se corregirá o provocará una revisión explícita del alcance; no se ocultará con reintentos indiscriminados.

## Fase 0. Validar viabilidad y fijar contratos

### Trabajo

- 0.1. Convertir los casos acordados en recorridos verificables: invitar usuario, conceder acceso a dos apps, SSO, registro propio, retirada de acceso y recuperación.
- 0.2. Seleccionar bibliotecas mantenidas para servidor OIDC, firma, contraseñas y SQLite. Documentar cobertura y responsabilidades que no resuelven. Una biblioteca cliente OAuth no se aceptará como servidor completo.
- 0.3. Construir un prototipo desechable de Authorization Code + PKCE, discovery, JWKS y userinfo, con un cliente público y otro confidencial de implementaciones distintas.
- 0.4. Probar SQLite con bases por app y comprobar el coste de consultar identidad/membresía en la base global por petición.
- 0.5. Definir IDs, normalización de email, errores, perfil OAuth/OIDC, contratos iniciales y modelo de permisos. Resolver si el tiempo real es imprescindible para la primera entrega.
- 0.6. Documentar dominios, proxy, rutas de backchannel y presupuesto de CPU, memoria y disco.

### Pruebas

- Login y verificación de ID token desde ambos clientes sin código especial para el proveedor.
- Rechazo de verifier PKCE erróneo, código reutilizado y redirect no registrado.
- Lecturas y escrituras concurrentes, bloqueo de una base, crecimiento del número de apps y límites de conexiones.
- Pequeño ensayo de cambio de esquema con registros existentes y fallo antes de confirmar.
- Matriz de rutas OIDC y API detrás de una configuración de ensayo de Authelia.

### Criterio de salida

Informe de viabilidad con bibliotecas concretas, pruebas reproducibles, perfil de protocolo y carga objetivo fijados. Si no hay una base razonable para mantener el servidor de identidad, se revisará esa parte antes de desarrollar el producto. Si SQLite no cumple la carga, se revisará el motor antes de fijar la persistencia.

### Objetivo de carga provisional para el ensayo

Como punto de partida a validar en esta fase: VPS equivalente a 2 vCPU/4 GiB, 50 aplicaciones registradas, 5.000 usuarios globales y 100.000 registros en la app más activa. Perfil: 50 solicitudes/s durante 15 minutos, 80 % lecturas y 20 % escrituras, con consultas indexadas y respuestas acotadas, más ráfagas de 20 logins concurrentes.

Umbrales iniciales propuestos: p95 menor de 300 ms en lecturas, 500 ms en escrituras y 1 s en login procesado por el servidor, excluyendo interacción humana, Authelia y correo. Errores inesperados inferiores al 0,1 %, cero escrituras perdidas y cero errores de aislamiento. Se registrará memoria, CPU, disco y descriptores; se acordará su presupuesto tras medir la base. Estas cifras son criterios de ensayo propuestos, no capacidad demostrada ni compromiso de servicio.

## Fase 1. Crear la base del servicio y la persistencia

### Trabajo

- Crear workspace, servidor HTTP y configuración validada; contenedor sin privilegios ni socket Docker.
- Implementar base global, bases por aplicación y migraciones internas versionadas.
- Implementar IDs estables, directorios derivados de IDs y acceso a disco sin rutas arbitrarias.
- Crear errores uniformes, logs estructurados sin secretos y estado de salud/disponibilidad.
- Añadir inicialización local del administrador y protección frente a ejecutar dos escritores sobre el mismo volumen.
- Incorporar el primer workflow de CI de v2, independiente del pipeline de v1.

### Pruebas

- Arranque vacío, reinicio y reapertura de datos sin pérdida; configuración incompleta produce error claro.
- Migraciones repetidas no duplican ni dañan estructura; versión de almacenamiento incompatible impide arranque inseguro.
- Dos procesos sobre el mismo volumen: solo uno puede escribir.
- Rechazo de IDs/rutas maliciosas, enlaces simbólicos inesperados y directorios fuera del volumen.
- Disco lleno, permisos insuficientes y cierre durante una transacción: no se confirma una operación parcial.
- El contenedor funciona como usuario no root y no necesita Docker del host.

### Criterio de salida

CI compila y ejecuta integración contra almacenamiento real. La instalación puede iniciarse y recuperarse sin intervención sobre ficheros internos. El bootstrap no permite crear administradores mediante una ruta pública.

## Fase 2. Implementar usuarios, invitaciones y sesiones

### Trabajo

- Usuarios globales, estados, credenciales con Argon2id y cambios de email verificados.
- Invitaciones por aplicación, verificación, establecimiento de contraseña y recuperación mediante SMTP.
- Sesiones persistentes con cookies limitadas al host, caducidad, rotación y revocación.
- Protección CSRF de formularios y límites de intentos; respuestas de recuperación sin enumeración de cuentas.
- Separar administrador global de usuario normal. No implementar MFA todavía.

### Pruebas

- Crear/invitar una cuenta, recibir correo en SMTP de prueba, verificar y entrar; reiniciar sin perder la sesión válida.
- Invitaciones duplicadas y concurrentes no crean dos usuarios ni dos membresías equivalentes.
- Enlaces caducados, consumidos o destinados a otro usuario no sirven; dos consumos simultáneos producen un único éxito.
- Recuperar contraseña revoca las sesiones según el contrato fijado y no permite reutilizar tokens.
- Cambiar email mantiene ID, propiedad y membresías; email sin verificar no permite asumir otra cuenta.
- Ausencia de contraseña o tokens en logs/base en claro; validación del hash y sus parámetros.
- Cookie alterada, fijación de sesión, CSRF, límites de intentos y peticiones con cuerpos excesivos.
- Fallo SMTP deja invitación reintentable y no un acceso activado por error.

### Criterio de salida

Ciclo de cuenta completo por HTTP y navegador. Ningún enlace reutilizado, usuario desactivado o sesión revocada consigue autenticar. Coste del hash medido sin agotar recursos bajo el perfil de carga.

## Fase 3. Implementar aplicaciones y autorización

### Trabajo

- Catálogo de aplicaciones y varios clientes OAuth por app.
- Membresías y roles por aplicación, con denegación por defecto.
- API administrativa para conceder/retirar accesos, sin permitir escalada a administrador global.
- Principales de servicio con capacidades, expiración y claves almacenadas mediante hash.
- Auditoría de cambios de acceso y eliminación de aplicaciones mediante estado de borrado y limpieza reintentable.

### Pruebas

- Ejecutar la matriz de actores sobre crear/ver/editar apps, clientes, membresías, roles y claves.
- Administrador de A no puede gestionar B ni promoverse a administrador global.
- Conceder A a un usuario ya existente no crea otra identidad; invitar a B no concede otras apps.
- Un principal de servicio de A no puede usar capacidades ajenas ni recursos de B.
- Retirar membresía o revocar clave bloquea nuevas solicitudes confirmada la transacción.
- Peticiones concurrentes de alta/baja no dejan accesos duplicados ni inconsistentes.
- Interrupción del borrado: la app queda inaccesible y el reinicio completa la limpieza sin afectar a otra.

### Criterio de salida

Todos los permisos se comprueban en servidor mediante una política común. La suite de aislamiento pasa tanto con IDs válidos ajenos como con IDs inexistentes.

## Fase 4. Implementar OAuth2, OpenID Connect y SSO

### Trabajo

- Implementar el perfil de protocolo validado en la fase 0: discovery, autorización, token, JWKS, userinfo, revocación y logout.
- Registrar clientes públicos y confidenciales, orígenes y redirects exactos.
- Códigos de un uso, PKCE S256, tokens con issuer/audience correctos y refresh tokens rotatorios.
- Persistencia y rotación de claves con transición de validación; separar ID token de access token.
- Definir logout local, central y de aplicaciones cliente, con límites explícitos para validación offline.
- Crear las dos aplicaciones de referencia definitivas.

### Pruebas

- Usuario de A/B inicia sesión una vez; B obtiene sus propios tokens sin pedir contraseña otra vez. Usuario solo de A no entra en B.
- Dos sesiones de navegador distintas no comparten usuario ni concesiones.
- Manipular client ID, redirect, verifier, código, nonce, issuer, audience, algoritmo o firma produce el rechazo correspondiente.
- Códigos usados simultáneamente solo se canjean una vez.
- Renovación correcta, reutilización de refresh token y revocación de familia; comportamiento de dos pestañas conforme al contrato.
- Cambio de roles, cuenta desactivada, cliente desactivado o membresía retirada impiden nuevas autorizaciones y renovaciones.
- Logout con retorno malicioso se rechaza; logout central impide renovar, y el límite de tokens offline se verifica con reloj controlado.
- Rotación de claves durante sesiones activas y reinicio; claves antiguas válidas solo durante la ventana prevista.
- Clientes independientes y herramientas de conformidad sobre el perfil anunciado; comprobación separada del cliente público y confidencial.
- Navegador tras Authelia y backend sin cookies: cada ruta conserva su comportamiento de protocolo.

### Criterio de salida

SSO completo reproducible con las dos integraciones. Ninguna prueba de tokens, redirects, aislamiento o renovación queda pendiente. Documentar cualquier capacidad OIDC no implementada; no anunciar certificación por pasar pruebas internas.

## Fase 5. Implementar colecciones y migraciones de esquema

### Trabajo

- Catálogo local de colecciones, campos tipados y tabla SQL por colección.
- IDs físicos independientes de nombres visibles, índices limitados y relaciones dentro de la misma app.
- Definir decimales, fechas UTC, valores nulos, valores por defecto y tamaño máximo de JSON/texto.
- Vista previa de cambios, versión de esquema y aplicación serializada con registros de recuperación.
- Separar ampliaciones compatibles de conversiones destructivas que necesitan confirmación explícita.

### Pruebas

- Crear y renombrar colecciones/campos manteniendo IDs y valores.
- Añadir un campo opcional sobre registros existentes; verificar defaults y nulos.
- Cambiar un tipo o exigir un valor con datos incompatibles se rechaza antes de perder información.
- Restricciones e índices detectan duplicados; la creación fallida conserva el esquema anterior.
- Relaciones inexistentes o entre apps se rechazan; borrar un destino respeta la política de relación definida.
- Dos cambios simultáneos se serializan o producen conflicto, nunca una mezcla de versiones.
- Terminar el proceso antes/durante/después del cambio y reabrir: esquema íntegro y estado de recuperación conocido.
- Nombres parecidos a SQL y entradas maliciosas no se convierten en identificadores ejecutables.

### Criterio de salida

Todos los cambios soportados tienen comportamiento definido con datos existentes. Se recupera una migración interrumpida sin editar manualmente tablas ni perder registros.

## Fase 6. Implementar API de registros y permisos de datos

### Trabajo

- CRUD, validación de campos, filtros estructurados, orden estable y cursor de paginación.
- Políticas por operación: rol, propietario y combinaciones limitadas; campos reservados y protegidos.
- Concurrencia mediante versión/ETag e If-Match, con contrato de conflictos documentado.
- Referencias a usuarios globales y reglas para cuentas desactivadas o eliminadas.
- Contrato OpenAPI y pruebas HTTP comunes para usuarios y principales de servicio.

### Pruebas

- Operaciones CRUD con todos los tipos, nulos, límites y errores de validación.
- Propietario A no puede ver ni editar registros de otro; no puede cambiar owner ni campos protegidos para apropiárselos.
- Listado, consulta por ID, relaciones, conteos y filtros aplican la misma política sin revelar registros ajenos.
- Tokens de B, IDs de B y filtros/expansiones manipulados no permiten acceder a A.
- Inyección SQL, filtros profundos, órdenes inválidos, cursores alterados y expansión excesiva se rechazan o limitan.
- Dos ediciones con la misma versión: solo una gana y la otra recibe conflicto; rollback conserva todos los valores previos.
- Paginación sobre un conjunto estable no duplica ni omite registros; con cambios concurrentes respeta la semántica documentada, sin prometer una instantánea si no existe.
- ID token usado como access token, clave de esquema usada como usuario y permisos desactualizados se rechazan.
- Prueba de carga sobre escrituras en una app y en varias, incluyendo coste global de identidad.

### Criterio de salida

API usable desde las dos apps de ejemplo sin usar funciones administrativas. Matriz de aislamiento completa, contrato de errores estable y ausencia de pérdida silenciosa por concurrencia.

## Fase 7. Implementar archivos privados

### Trabajo

- Carga temporal, validación, metadatos, confirmación y movimiento al almacenamiento definitivo.
- Límites de tamaño/tipo, nombres físicos generados y permisos asociados a colección/registro.
- Descarga autenticada y permisos temporales acotados, sin servir el volumen como directorio público.
- Limpieza de temporales y huérfanos con recuperación tras fallo.
- Tratamiento de contenido activo para no ejecutarlo en el origen de autenticación/panel.

### Pruebas

- Subir, asociar, descargar, reemplazar y borrar; hash del archivo coincide.
- Usuario sin permiso, app B, cuenta revocada y enlace caducado no descargan el archivo.
- Cambiar permisos del registro afecta a nuevas descargas; una descarga ya iniciada tiene comportamiento documentado.
- Path traversal, symlinks, nombre engañoso, HTML/SVG activo, MIME declarado falso y archivo excesivo.
- Interrupción en cada paso: temporal, escritura completa, metadatos y movimiento. La recuperación no publica un archivo parcial.
- Borrado concurrente del registro, falta de disco y limpieza repetida sin borrar archivos válidos.

### Criterio de salida

Las descargas respetan las mismas políticas que los datos. No hay acceso directo al volumen ni archivos a medio publicar; las tareas de limpieza son reintentables.

## Fase 8. Construir el panel unificado

### Trabajo

- Aplicar el diseño Operaciones al nuevo backend: tabla, búsqueda, filtros y detalle con contexto de app siempre visible.
- Pantallas de usuarios, invitaciones, membresías, clientes OIDC, colecciones, registros, archivos y auditoría.
- Formularios de cambios destructivos con previsualización y confirmación; mensajes de error accionables.
- Conexión con URLs, ejemplos y copia de credenciales de una sola visualización.
- Navegación móvil, teclado, foco, etiquetas y estados de carga/vacío/error.

### Pruebas

- Desde una instalación nueva: administrador crea app, invita usuario, configura colección y registra datos sin salir de LoboBase.
- Usuario invitado acepta correo, entra en dos apps y ve permisos diferentes con una identidad común.
- Retirar acceso desde el panel impide nuevas operaciones desde la app cliente.
- Navegar entre A/B y usar historial/pestañas no aplica cambios al contexto equivocado.
- Cada formulario preserva CSRF y vuelve a comprobar permisos en servidor, incluso con HTML antiguo.
- Móvil y escritorio sin desbordamientos; teclado, foco tras errores y confirmaciones destructivas.
- Claves generadas no aparecen después de recargar ni en historial de auditoría o cachés.
- Verificación de escape de nombres, registros y mensajes para prevenir ejecución de contenido introducido por usuarios.

### Criterio de salida

Los recorridos esenciales funcionan por navegador sin entrar en otra administración. El panel no añade privilegios ni depende de esconder botones para proteger operaciones.

## Fase 9. Implementar operación, copias y restauración

### Trabajo

- Configuración de despliegue aislada, salud/disponibilidad, límites, métricas y auditoría con retención.
- Backup consistente del conjunto: base global, bases de apps, archivos, versiones e inventario de integridad.
- Ventana de mantenimiento que drena mutaciones y permite terminar o rechazar operaciones en curso de forma definida.
- Restauración completa y por app; validación de IDs globales y claves de cifrado.
- Invalidación de sesiones/credenciales después de restaurar, sin depender solo de un contador contenido en la copia antigua.
- Procedimiento de actualización del binario y formato de datos, con condiciones de downgrade documentadas.

### Pruebas

- Generar copia mientras hay tráfico: la pausa se respeta y el conjunto restaurado es coherente.
- Restaurar en un host vacío y comprobar cuentas, membresías, relaciones, registros y hashes de archivos.
- Copia corrupta, archivo ausente, versión incompatible o clave incorrecta provocan rechazo antes de activar el servicio.
- Restaurar A no sobrescribe B; referencias a usuarios ausentes quedan bloqueadas para resolución explícita.
- Sesión/refresh token revocado después de crear la copia sigue sin poder usarse tras restaurarla.
- Pérdida de clave y falta de destino de backup tienen diagnóstico y procedimiento, sin éxito falso.
- Fallo en mitad de restauración deja el destino sin activar, recuperable y separado del origen intacto.
- Actualizar y volver a la versión anterior con una copia compatible; si el downgrade no es seguro, se restaura la copia completa ensayada.

### Criterio de salida

Restauración real repetible. Registrar duración, punto de recuperación y pérdida máxima de datos según frecuencia de copia. Los objetivos RPO/RTO se fijan con esas medidas y no se prometen antes del ensayo.

## Fase 10. Validación integral y release candidata

### Trabajo

- Consolidar CI y una release candidata v2 independiente de las imágenes `latest` usadas por v1.
- Ejecutar el entorno completo con proxy, Authelia, SMTP de prueba y clientes de referencia.
- Revisar autenticación, permisos, secretos, dependencias, límites y exposición de endpoints.
- Ejecutar perfiles de carga acordados, sesiones prolongadas y fallos de disco/proceso/red/correo.
- Documentar instalación, operación, integración, restricciones del protocolo y recuperación.

### Pruebas

- Suite completa de fases anteriores desde un checkout y volumen vacíos.
- Recorridos web y servidor detrás del perímetro; CORS/CSRF, cookies entre dominios, cabeceras proxy falsas y backchannels.
- Protocolo con clientes independientes y suite de conformidad aplicable; revisión especializada del componente de identidad antes de datos reales.
- Matriz de aislamiento con carga simultánea: no solo con peticiones secuenciales.
- Ensayo sostenido de al menos 24 horas con mezcla reproducible: rotaciones, renovaciones, cambios de permisos, consultas, archivos y copia. Medir crecimiento de memoria y almacenamiento.
- Comparar p95, errores, CPU, memoria y bloqueos con los umbrales cerrados en fase 0.
- Contenedor sin privilegios, sin socket Docker y con sistema de archivos restringido salvo volúmenes necesarios.
- Comprobar que tags y pipeline de desarrollo no pueden reemplazar las imágenes de v1 por accidente.

### Criterio de salida

Todas las pruebas obligatorias pasan. Sin defectos pendientes que permitan acceso ajeno, asumir cuentas, perder datos confirmados o impedir recuperación. Una revisión no realizada se registra como pendiente, no como aprobada. Release candidata identificada por versión y digest, con informe de pruebas.

## Fase 11. Piloto con una aplicación nueva

### Trabajo

- Desplegar v2 en dominio y volumen independientes; mantener v1 operativo.
- Crear una aplicación nueva de alcance acotado con varios roles y datos representativos.
- Incorporar usuarios de prueba y después un grupo controlado de uso real, una vez superada la fase 10.
- Medir operación y experiencia: alta, SSO, cambios de esquema, datos, archivos y recuperación.
- Ejecutar un ciclo de actualización y una restauración en una réplica del piloto.

### Pruebas

- Uso durante al menos una semana con una lista explícita de tareas; el tiempo transcurrido por sí solo no equivale a aprobación.
- Login inicial, expiración de sesión, renovación y cambio de aplicación en los navegadores objetivo.
- Cambios de roles y cuenta desactivada durante sesiones abiertas.
- Crecimiento de datos y archivos; errores y límites visibles y diagnosticables.
- Simulacro de incidente y recuperación por una persona siguiendo únicamente el manual.
- Verificación de que v1 y sus aplicaciones no se ven afectadas por actualizaciones o fallos de v2.

### Criterio de salida

Recorridos de uso completados, métricas aceptables y recuperación documentada. Cada incidencia queda corregida o clasificada como limitación compatible con el alcance antes de iniciar una migración.

## Fase 12. Diseñar y ejecutar la migración por aplicación

Esta fase se detalla tras el piloto usando un inventario real; no modifica el nuevo contrato para imitar los motores anteriores.

### Trabajo

- Inventariar colecciones, tipos, reglas, ficheros, integraciones y formas de login usadas realmente.
- Crear correspondencias explícitas de identidades Rauthy/PocketBase a usuarios globales v2. No fusionar por email sin evidencia de titularidad.
- Determinar si las contraseñas pueden migrarse de forma segura o requieren invitación/restablecimiento; invalidar sesiones antiguas en el corte.
- Crear exportadores/importadores versionados e idempotentes, preservando relaciones y trazabilidad de IDs.
- Adaptar una app cliente al nuevo login/API y ensayar con una copia de datos.
- Definir ventana de corte sin escrituras, exportación final, verificación, cambio de endpoints y condiciones de retorno.

### Pruebas

- Comparar conteos, valores, relaciones, propietarios y hashes de archivos; cualquier transformación tiene reconciliación definida.
- Dos ejecuciones del importador no duplican usuarios, registros ni archivos.
- Reglas migradas conservan el acceso esperado y nunca amplían permisos sin decisión explícita.
- Correos duplicados, cuentas sin verificar, usuarios borrados y relaciones huérfanas tienen tratamiento conocido.
- Pruebas completas del cliente adaptado contra v2: login, SSO, consultas, escrituras, archivos y logout.
- Ensayo de corte y retorno con la copia del sistema anterior intacta.
- Si v2 ya recibió escrituras reales, el retorno requiere reconciliarlas o una política de pérdida expresamente aceptada. Cambiar solo el proxy de vuelta no se considerará rollback seguro.

### Criterio de salida

Aceptar una aplicación cada vez tras la reconciliación y prueba funcional. No retirar Rauthy/PocketBase hasta que todas las dependencias estén identificadas, migradas y fuera del periodo de observación y conservación de copias acordado.

## Pipeline de calidad propuesto

| Momento | Comprobaciones |
| --- | --- |
| Cada PR de v2 | Compilación, formato, análisis estático, unitarias e integración de módulos afectados |
| Cada cambio en identidad/permisos | Suite negativa de protocolo, sesiones y aislamiento |
| Integración de una fase | HTTP, SQLite/archivos/SMTP reales y fallos inducidos de esa fase |
| Candidata a release | Suite completa, navegador con Authelia, interoperabilidad y recuperación |
| Antes del piloto | Carga objetivo y ensayo sostenido; revisión de identidad y autorización |
| Antes de migrar una app | Importación de ensayo, reconciliación y prueba de retorno |

Los comandos y nombres exactos de jobs se introducirán junto con el workspace de la fase 1. Los resultados se conservarán como artefactos de CI asociados a una revisión concreta. No se exigirán pruebas largas de todas las capas para un cambio aislado de texto, pero no se omitirá integración al cerrar una fase.

## Seguimiento y alcance posterior

Para cada fase se mantendrá una ficha con tareas pendientes, contrato afectado, pruebas necesarias, evidencias, incidencias y criterio de salida. Se podrá dividir una fase en PR pequeñas; fusionar una PR no declara completada la fase.

MFA propio, proveedores externos de login, tiempo real, permisos avanzados por equipos, scripts de usuario, S3 y alta disponibilidad requieren fases posteriores específicas. Si la fase 0 detecta que alguna es necesaria para el primer piloto, se incorporará con pruebas y dependencia explícitas, en lugar de dejar una dependencia implícita para el final.

No se fija una fecha final: el mayor riesgo de esfuerzo es el servidor de identidad y su validación. Al terminar la fase 0 se podrá estimar el resto por tareas con las bibliotecas, perfiles y límites ya comprobados. El primer hito ejecutable es demostrar SSO entre dos aplicaciones y denegación de acceso a una tercera, en un entorno aislado.
