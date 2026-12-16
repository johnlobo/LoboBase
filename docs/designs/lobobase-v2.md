# LoboBase v2: identidad y datos propios

Estado: propuesta inicial, pendiente de validación técnica. No autoriza cambios en producción.
Fecha: 2026-12-16.
Responsable de producto: johnlobo.

Plan de ejecución: [fases, pruebas y criterios de salida](lobobase-v2-plan.md).

## Problema y objetivo

LoboBase requiere hoy administrar el panel, Rauthy y una instancia PocketBase por aplicación. El usuario cambia de interfaces y se encuentra con cuentas administrativas e identidades representadas en varios sistemas. La integración también exige coordinar clientes OIDC, contenedores, credenciales y sesiones de dos motores.

Se propone un producto con una administración común, un directorio global de usuarios, permisos por aplicación y un motor de colecciones con API automática. LoboBase sustituirá las funciones necesarias de Rauthy y PocketBase; seguirá utilizando bibliotecas mantenidas para criptografía, protocolos y almacenamiento.

El diseño nuevo no estará condicionado por las APIs actuales. La migración de aplicaciones, usuarios y datos se diseñará después, antes de cualquier retirada del sistema existente. No se presupone que los tokens, SDK, hashes de contraseña ni identificadores actuales sean compatibles.

## Requisitos acordados

- Un panel para administrar aplicaciones, usuarios, accesos, colecciones y registros.
- Una identidad LoboBase por persona, reutilizable entre aplicaciones.
- Acceso concedido por aplicación; conocer una contraseña válida no concede acceso a todas.
- SSO entre aplicaciones autorizadas.
- Servidor OAuth2 y OpenID Connect propio.
- Colecciones y campos definidos desde el panel, con API de datos automática.
- Authelia como acceso perimetral, con usuarios independientes de los de LoboBase.
- MFA propio en una segunda fase.
- Libertad para cambiar el diseño y las APIs, con migración posterior.

Las decisiones que siguen son recomendaciones de arquitectura, no requisitos ya aprobados individualmente.

## Arquitectura recomendada

Un servicio Rust, basado en Axum como el panel actual, dividido en módulos con límites explícitos. Un proceso y una imagen Docker para ejecutar LoboBase. Las aplicaciones cliente siguen siendo servicios externos.

```mermaid
flowchart TD
  B[Navegador] --> P[Proxy y Authelia]
  P --> L[LoboBase]
  A[Backend de una aplicación] -->|HTTPS y credenciales de LoboBase| L
  L --> I[Identidad y OpenID Connect]
  L --> C[Catálogo y administración]
  L --> D[Colecciones y API de datos]
  L --> F[Archivos]
  I --> G[(Base global)]
  C --> G
  D --> X[(Base de cada aplicación)]
  F --> V[Archivos de cada aplicación]
```

La ruta de backends requiere una política explícita del proxy: las llamadas con tokens no deben recibir un formulario HTML de Authelia. No supone exponer indiscriminadamente todos los endpoints.

El servicio ya no necesitará el socket de Docker para crear bases de datos. Dar de alta una aplicación creará metadatos y almacenamiento, no un contenedor. Habrá una única versión del motor de datos para todas las aplicaciones.

Contrapartida: un fallo del proceso afecta a todas las aplicaciones. Separar bases aísla sus datos y bloqueos de escritura, pero no aporta aislamiento de procesos ni protección frente a una vulnerabilidad del servicio.

## Almacenamiento y despliegue

### Hipótesis inicial

Un VPS, una instancia escritora de LoboBase, almacenamiento local persistente y carga moderada. No hay mediciones de concurrencia o volumen de datos: todavía no puede afirmarse que esta arquitectura cubra la carga real.

- Una base SQLite global: usuarios, credenciales, aplicaciones, clientes OAuth, membresías, sesiones, claves de servicio y auditoría administrativa.
- Una base SQLite por aplicación: colecciones, versiones de esquema, registros e índices.
- Un directorio de archivos por aplicación, localizado por ID interno, no por una ruta aportada por el cliente.
- Copias en un destino diferente del volumen activo.

SQLite evita añadir otro servicio de base de datos. Su límite relevante es la escritura concurrente por base. Si las pruebas muestran contención sostenida o aparece la necesidad de varios servidores escritores, se reevaluará PostgreSQL. No se promete intercambiar motores sin trabajo de adaptación.

Las conexiones se abrirán con límites y cierre por inactividad para evitar multiplicar conexiones y descriptores con cada aplicación. Las consultas tendrán límites de tiempo, tamaño y complejidad. Se medirán por separado la base global y las bases de datos de las aplicaciones.

## Modelo de identidad y acceso

| Entidad | Responsabilidad |
| --- | --- |
| Usuario | ID estable, email verificado, perfil y estado global |
| Credencial | Hash de contraseña y versión; futuros métodos sin cambiar el ID |
| Aplicación | Unidad de autorización y datos |
| Cliente OAuth | Integración web, móvil o backend vinculada a una aplicación |
| Membresía | Relación entre usuario y aplicación, con estado y roles |
| Sesión central | Sesión del navegador en el servidor de identidad |
| Concesión OAuth | Autorización de una sesión para un cliente y sus permisos |
| Principal de servicio | Identidad de un proceso, limitada a una aplicación |

Una aplicación puede tener varios clientes: por ejemplo web y móvil. No se confundirá una aplicación con un único cliente OAuth.

El ID del usuario se utilizará para permisos, propiedad y `sub`. El email puede cambiar y no será una clave de relación. No se fusionarán cuentas por coincidencia de correos no verificados. Se documentará la normalización del correo sin reglas particulares de proveedores, como eliminar puntos o sufijos `+`.

### Alta de usuarios

Registro público desactivado inicialmente. El administrador concede acceso por email:

1. Si existe un usuario verificado, se crea o actualiza su membresía.
2. Si no existe, se crea una invitación pendiente para esa aplicación.
3. Un enlace de un solo uso verifica el correo y permite establecer la contraseña o entrar con la cuenta existente.
4. Aceptar una invitación no revela ni modifica permisos de otras aplicaciones.

Se requiere SMTP en producción para invitaciones y recuperación. Los tokens de invitación y recuperación tendrán caducidad, uso único y almacenamiento mediante hash. Las respuestas públicas no revelarán si un email existe.

Los administradores globales y los usuarios de aplicaciones usarán el mismo directorio; el rol de administración global se concede explícitamente. Tener rol `admin` en una aplicación no permite administrar toda la instalación. El primer administrador se provisionará mediante un comando local de un solo uso, sin registro público de administradores.

### SSO

Una cookie segura del servidor de identidad representa la sesión central. Cada aplicación usa una redirección OIDC para obtener sus tokens, sin leer esa cookie ni compartirla con otros subdominios.

Ejemplo: Ana entra en crtrainer. Al abrir facturación, esta inicia su flujo OIDC. LoboBase reconoce la sesión central y comprueba su membresía de facturación. Si está autorizada, emite tokens para facturación sin pedir otra vez la contraseña. Si no está autorizada, deniega el acceso aunque exista sesión central.

Authelia conserva su propio login y no se vincula automáticamente a este usuario. No se confiará en una cabecera de email como sustituto de la autenticación de LoboBase.

## Servidor de identidad: primera versión

Perfil deliberadamente acotado: aplicaciones propias, clientes registrados por administradores y login con Authorization Code + PKCE S256. Clientes públicos sin secretos y confidenciales con autenticación de cliente.

Interfaz propuesta:

| Endpoint | Función |
| --- | --- |
| `/.well-known/openid-configuration` | Descubrimiento del proveedor |
| `/oauth/authorize` | Inicio y comprobación de la autorización |
| `/oauth/token` | Canje de códigos y renovación |
| `/oauth/jwks` | Claves públicas de firma |
| `/oauth/userinfo` | Perfil autorizado del usuario |
| `/oauth/revoke` | Revocación de concesiones o refresh tokens autorizados |
| `/oauth/logout` | Cierre de sesión, con destino de retorno validado |

Estos endpoints no sustituyen por sí solos una especificación de conformidad. Se fijará el perfil soportado y se comprobará con clientes OIDC independientes y pruebas de protocolo. No se anunciará certificación OpenID sin obtenerla.

- Códigos cortos, de un solo uso y ligados a cliente, URI de retorno y PKCE.
- Coincidencia exacta de direcciones de retorno registradas; sin comodines ni redirecciones arbitrarias.
- Cookies de sesión `Secure`, `HttpOnly`, limitadas al host; protección CSRF de los formularios.
- Comprobación de `state` por el cliente y de `nonce` donde corresponda; validación del protocolo mediante bibliotecas.
- ID token para identificar al usuario ante el cliente; access token para llamar a la API. No son intercambiables.
- Tokens firmados asimétricamente mediante bibliotecas mantenidas, con rotación de claves y JWKS.
- Audience del access token vinculada a la API de la aplicación; cliente autorizado en `azp` cuando corresponda.
- Access tokens de 5 minutos como valor inicial propuesto; duración de sesiones y renovación configurable con máximos.
- Refresh tokens opacos, almacenados mediante hash, rotación y revocación de la familia ante reutilización.
- Contraseñas con Argon2id y parámetros medidos en el hardware destino; límites de intentos y de consumo de recursos.
- Sin flujo implicit, password grant, registro dinámico de clientes ni proveedores sociales en el primer alcance.

Las bibliotecas de protocolo y criptografía se seleccionarán tras comprobar cobertura, mantenimiento y compatibilidad. Un cliente OAuth no equivale a una biblioteca completa de servidor OIDC; si no hay una base mantenida adecuada, este punto puede exigir revisar el alcance o conservar temporalmente un proveedor existente.

### Revocación y logout

La API propia comprobará, además de la firma y expiración, el estado del usuario, la membresía, el cliente y la sesión/concesión. Retirar acceso bloqueará las nuevas peticiones una vez confirmada la transacción, sin depender de roles antiguos dentro del JWT. No habrá caché permisiva de estas comprobaciones en la primera versión.

En operaciones ya iniciadas habrá un punto de autorización definido al comenzar la transacción; no se promete cancelar una operación en curso. Los tokens de archivos se comprobarán también contra el estado actual.

Un backend externo que valide tokens sin consultar LoboBase puede aceptar un token hasta su expiración, inicialmente cinco minutos. Cerrar la sesión central impide nuevas autorizaciones y renovaciones, pero no borra automáticamente las cookies propias de todos los clientes. La propagación del logout a clientes debe especificarse y probarse; no se promete cierre instantáneo universal.

## Datos: colecciones y registros

El esquema se administrará desde el panel o mediante API de gestión. Cada colección tendrá ID estable, nombre, campos tipados, índices permitidos y políticas. Campos iniciales: texto, entero, decimal con semántica definida, booleano, fecha/hora UTC, JSON limitado, relación y archivo.

Se propone una tabla SQL por colección. Los nombres físicos de tablas y columnas derivarán de IDs internos; no se interpolarán nombres o expresiones del usuario. Los registros tendrán ID estable, fechas de creación y modificación y una versión para detectar escrituras concurrentes.

El catálogo global identifica aplicaciones; los esquemas de sus colecciones viven en su base local. Las relaciones entre registros se limitan a la misma aplicación. Un campo de usuario guarda el ID global, sin duplicar credenciales ni depender de una clave foránea entre bases.

No habrá transacciones distribuidas entre identidad y datos. Desactivar un usuario no borrará sus registros. La eliminación física de usuarios y la reasignación de registros requerirán una operación explícita y reintentable.

### API propuesta

| Ruta | Uso |
| --- | --- |
| `/api/v1/apps/{app_id}/collections/{collection_id}/records` | Listar y crear registros |
| `/api/v1/apps/{app_id}/collections/{collection_id}/records/{record_id}` | Leer, actualizar y borrar |
| `/api/v1/apps/{app_id}/files/{file_id}` | Acceso controlado a archivos |
| `/api/v1/admin/apps/...` | Gestión de aplicaciones y esquemas |
| `/api/v1/admin/users/...` | Gestión global de usuarios y accesos |

Se publicará OpenAPI antes de crear SDK. Las rutas son una propuesta de contrato, no una API ya implementada.

Listados con tamaño máximo, orden estable por ID y paginación mediante cursor. Los filtros se representarán como una estructura validada con operadores limitados; se traducirán a SQL parametrizado. Sin SQL arbitrario ni ejecución de código aportado desde el panel. Las relaciones expandidas tendrán límites de profundidad y cantidad.

La versión de un registro permitirá actualizaciones condicionales con `ETag`/`If-Match` y conflicto explícito ante una edición concurrente. El contrato de errores distinguirá datos inválidos, conflictos y falta de autorización, sin revelar existencia de recursos ajenos.

### Permisos

Denegación por defecto y evaluación común para panel, API y descarga de archivos.

Primero se comprueba la identidad y pertenencia a la aplicación. Después, la política de la colección para listar, leer, crear, editar o borrar. Los filtros del cliente siempre se combinan con restricciones del servidor.

La primera versión ofrecerá reglas estructuradas: rol requerido, propietario igual al usuario actual y combinaciones limitadas AND/OR. Una regla sobre equipo requerirá una entidad de equipo y membresía explícitas; no se asumirá que los roles resuelven ese caso. Expresiones generales y scripts quedan fuera del primer alcance.

En creación, el servidor puede asignar el propietario. En edición, se evalúan el registro actual y el resultado propuesto para impedir apropiarse de un registro o cambiar un campo protegido. No habrá acceso público anónimo en la primera versión salvo que se incorpore como decisión explícita.

Las claves para procesos representarán un principal limitado a una app y a capacidades concretas. Se mostrarán una vez, se almacenarán mediante hash y podrán caducar y revocarse. Las claves de gestión de esquema no se entregarán al navegador. No se reutilizarán contraseñas de un superusuario para todas las tareas.

## Esquemas y archivos

Las modificaciones de esquema generarán una versión y un plan previo. Añadir campos opcionales será una operación normal. Cambiar tipos, exigir un valor en datos existentes o eliminar campos requerirá validación y confirmación de pérdida potencial. Se serializarán los cambios por aplicación y se registrará su resultado. Una aplicación con migración fallida quedará identificada y recuperable, sin modificar silenciosamente otras apps.

Los archivos serán privados por defecto. Tendrán metadatos en la base de la aplicación, IDs generados por el servidor, límites de tamaño y ruta física independiente del nombre original. Subida temporal, validación y movimiento a ubicación final, con limpieza reintentable de huérfanos. La transacción SQL no se considera atómica con el sistema de archivos.

La descarga comprobará autorización o un permiso temporal acotado, sin publicar rutas directas al volumen. Los tipos activos se descargarán como adjuntos o desde un origen aislado para evitar ejecutar contenido del usuario en el origen de autenticación o administración.

## Administración y experiencia de desarrollo

Se conserva la dirección visual Operaciones: tabla de aplicaciones y detalle. El detalle incorporará Usuarios y roles, Colecciones, Archivos, Conexión y Actividad. Ya no enlazará a las administraciones de Rauthy o PocketBase.

Un cambio de aplicación cambiará el contexto de datos y permisos, manteniendo la identidad del operador. La interfaz indicará siempre la aplicación activa, especialmente en acciones destructivas.

El primer cliente objetivo será web. Un ejemplo de referencia mostrará login con una biblioteca OIDC estándar, acceso a datos con `fetch`, renovación y logout. Un SDK pequeño se incorporará solo después de estabilizar ese contrato. Compatibilidad con Firebase SDK o PocketBase SDK no forma parte del objetivo.

## Operación, límites y recuperación

- Un contenedor sin privilegios ni socket Docker; volumen persistente con permisos restrictivos.
- Configuración explícita de URL pública, proxy confiable, SMTP y límites de recursos.
- Una sola instancia escritora; bloqueo de arranque para impedir dos procesos sobre el mismo conjunto de datos.
- Límites de consultas, tamaño de registros, archivos, peticiones, esquemas e intentos de autenticación.
- Auditoría de cambios de permisos, claves, esquemas, cuentas y restauraciones; nunca tokens ni contraseñas en logs.
- Estado de salud, disponibilidad de almacenamiento, migraciones pendientes, latencia, contención SQLite y errores de correo.
- Contraseñas y claves de firma protegidas; claves privadas cifradas con una clave externa al volumen de datos.

### Copias y restauración

Una copia completa debe incluir base global, bases por aplicación, archivos y un manifiesto de versiones. Se propone una primera implementación con una ventana de mantenimiento: drenar escrituras y cambios de esquema/identidad/archivos, generar copias consistentes mediante mecanismos soportados de SQLite y copiar archivos mientras las mutaciones siguen detenidas. Una copia de archivos SQLite activos mediante `cp` no es suficiente.

La clave de cifrado necesaria para recuperar secretos requiere custodia separada y un procedimiento probado. Las copias incluirán verificación de integridad y restauración real en un entorno limpio.

Restaurar una base de aplicación requerirá comprobar que sus IDs globales de usuario siguen siendo válidos y bloquear registros con referencias sin resolver para su revisión. Restaurar identidad requiere invalidar sesiones y renovar la generación de credenciales de ejecución para que una copia antigua no reactive accesos retirados. La estrategia exacta de revocación tras restauración es un bloqueo de diseño antes de producción.

## Authelia y topología de acceso

Authelia protege el acceso perimetral del navegador. LoboBase sigue comprobando identidad y permisos en cada operación propia. No se gestionarán los usuarios de Authelia desde LoboBase.

Antes de desplegar se documentarán los dominios de identidad, panel y clientes, y las rutas de backchannel: token, discovery, JWKS y userinfo, además de las APIs llamadas por servidores. Las excepciones del proxy se limitarán a lo necesario; cada endpoint mantendrá sus controles de protocolo y autenticación.

Para clientes web en otros orígenes, CORS admitirá orígenes registrados y capacidades concretas, sin comodines con credenciales. Ni Authelia ni una cookie compartida se usarán para saltar las comprobaciones de audience o membresía.

## Alternativas y costes

| Alternativa | Ventaja | Coste o límite | Tratamiento |
| --- | --- | --- | --- |
| Panel propio sobre Rauthy y PocketBase | Reutiliza motores y funciones existentes | Mantiene tres sistemas y coordinación de identidades | No satisface por completo el objetivo expresado |
| Mantener compatibilidad con las APIs actuales | Reduce cambios en clientes existentes | Condiciona contratos y modelo nuevo | El usuario decidió posponer la migración |
| Un servicio propio con SQLite por app | Despliegue sencillo y separación de datos | Escritura concurrente limitada; un proceso común | Recomendación inicial a validar con carga |
| Un servicio propio con PostgreSQL | Facilita concurrencia y varios servidores | Añade un servicio, administración y copias diferentes | Reconsiderar si falla la hipótesis de un VPS |

No se ha demostrado aún que un proveedor OIDC propio reduzca el mantenimiento total: reduce servicios operativos, pero traslada a LoboBase la responsabilidad del protocolo. La selección de bibliotecas y la revisión de seguridad son condiciones de viabilidad.

## Fases y puertas de salida

1. **Validación técnica.** Prototipos desechables de servidor OIDC interoperable, autorización de consultas y almacenamiento/migración SQLite. Definir carga objetivo, bibliotecas y perfil de protocolo. Si la parte OIDC no es viable de mantener, revisar la sustitución completa antes de construir el producto.
2. **Identidad y catálogo.** Directorio, invitaciones, membresías, clientes, sesiones y SSO en un despliegue aislado. Dos aplicaciones de referencia con usuarios y permisos distintos.
3. **Datos y archivos.** Colecciones, API, políticas, cambios de esquema, concurrencia y archivos privados. Demostrar aislamiento entre dos apps.
4. **Administración y operación.** Panel común, auditoría, límites, empaquetado, copias y restauración comprobada.
5. **Piloto nuevo.** Una aplicación nueva con datos de prueba; medir funcionamiento y costes. Sin sustituir todavía las aplicaciones existentes.
6. **Migración posterior.** Inventario real, correspondencia de usuarios/IDs, conversión de reglas, importación de datos y archivos, adaptación de clientes, ensayo y rollback. Diseñar antes de tocar producción.

MFA, proveedores sociales, tiempo real, scripts, equipos avanzados, S3 y alta disponibilidad quedan fuera de la primera entrega propuesta. El tiempo real no se ha descartado como necesidad futura: debe confirmarse antes de fijar el contrato final.

## Pruebas necesarias para aceptar la primera versión

- Usuario autorizado en dos apps: entra una vez y obtiene tokens distintos para cada app. Usuario sin membresía: acceso denegado aunque tenga sesión central.
- Un token de A no puede leer ni modificar datos, esquemas o archivos de B, cambiando ruta, filtro, relación o identificador.
- No se puede asumir otra cuenta usando un email sin verificar, una invitación consumida o una recuperación antigua.
- Verificación de PKCE, código de un uso, redirects, issuer, audience, expiración, nonce y rotación de claves con clientes independientes.
- Reutilizar un refresh token revoca su familia. Desactivar una cuenta o membresía bloquea las nuevas peticiones y renovaciones propias.
- Políticas idénticas para listados, registros, edición, borrado y archivos; pruebas de cambio de propietario y campos protegidos.
- Dos ediciones concurrentes no se sobrescriben silenciosamente. Fallos durante cambios de esquema y cargas de archivo dejan estado recuperable.
- Backup y restauración real con cuentas, esquemas, relaciones y archivos; las sesiones antiguas no se reactivan.
- Matriz de navegador y backend detrás de Authelia: las APIs devuelven JSON de error y los endpoints OIDC conservan el comportamiento del protocolo.
- Pruebas de carga con número de aplicaciones, usuarios, tamaño de bases y mezcla de lecturas/escrituras acordados; medir percentiles de latencia, CPU, memoria y errores por bloqueo.

No se fijan cifras de rendimiento sin una carga objetivo. Tampoco se estima un plazo de implementación hasta cerrar el prototipo de identidad y las funciones de datos necesarias.

## Decisiones aún abiertas

1. Volumen objetivo y concurrencia de escritura; confirma o invalida SQLite y el despliegue de una instancia.
2. Necesidad de tiempo real en las primeras aplicaciones.
3. Campos y reglas suficientes para los primeros casos reales; necesidad de permisos por equipo.
4. Perfil exacto de logout y duración máxima de sesión y renovación.
5. Selección de bibliotecas y cobertura de conformidad OIDC.
6. Dominios y política de Authelia para navegadores y llamadas servidor a servidor.
7. Restauración parcial e invalidación de credenciales después de recuperar una copia.

## Fuentes de referencia

Consultadas el 2026-12-16. Describen los estándares y límites utilizados; no constituyen una revisión de seguridad de este diseño.

- [OpenID Connect Core](https://openid.net/specs/openid-connect-core-1_0.html): identidad sobre OAuth2, tokens y validaciones.
- [OpenID Connect Discovery](https://openid.net/specs/openid-connect-discovery-1_0.html): metadatos públicos del proveedor.
- [RFC 9700](https://www.rfc-editor.org/rfc/rfc9700.html): prácticas de seguridad OAuth2, PKCE y protección de tokens.
- [Usos de SQLite](https://www.sqlite.org/whentouse.html): límites de concurrencia y elección de almacenamiento local.
- [Usuarios de Firebase](https://firebase.google.com/docs/auth/users/): directorio compartido entre aplicaciones de un proyecto, no SSO por coincidencia de email entre proyectos.
- [Integración de Authelia](https://www.authelia.com/docs/): protección perimetral y flujo de autenticación mediante proxy.
