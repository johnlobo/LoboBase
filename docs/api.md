# API de gestión

Crea apps y configúralas desde tu proyecto o desde una IA. Para el flujo de trabajo paso a paso,
ver la [guía práctica](api-guia.md); esta página es la referencia. La API está en el dominio del
panel, bajo `/api/v1`, y responde en JSON. No aloja webs ni funciones y no permite borrar,
parar ni arrancar aplicaciones. Crear apps necesita la [clave de plataforma](#crear-apps-clave-de-plataforma);
el resto de rutas usan la clave de gestión de cada app.

Para trabajar con registros, ficheros y login, sigue usando la API de PocketBase y
[el manual de integración](integracion.md). **Poseer esta clave equivale a administrar esa app**:
permite cambiar su esquema, sus reglas de acceso y, con ellas, sus datos, además de su configuración
de login. Guárdala y compártela como una credencial de administración. Puede permitir
exponer datos sensibles de esa app; no garantiza que sus secretos queden inaccesibles. Entrégala
solo a personas o herramientas de confianza, úsala desde herramientas o servidores y nunca
en el navegador de tu aplicación.

## Obtener y revocar una clave

En el panel, abre **Clave de gestión** dentro de la app y pulsa **Generar clave**. Requiere la
sesión del panel (con passkey en producción) y CSRF. Solo hay una clave por app: generar otra
revoca la anterior. Guárdala al aparecer, porque no se vuelve a mostrar. **Revocar clave** la
invalida inmediatamente.

Tiene 256 bits aleatorios y el panel solo guarda su hash SHA-256. El estado se escribe de forma
atómica en `panel-data:/data/gestion.json`, con permisos 0600. Se vincula al identificador de la
instancia Docker: borrar la app y crear otra con el mismo nombre no recupera el acceso anterior.
Recrear su contenedor manualmente también exige generar una clave nueva.

Envía la cabecera:

```text
Authorization: Bearer CLAVE
```

La clave determina la app. No hay un parámetro de app, contenedor, URL de PocketBase o cliente
OIDC en las peticiones. El panel obtiene esos datos de su estado y de Docker, no del cuerpo HTTP.

## Crear apps: clave de plataforma

Se genera en la portada del panel, **Clave de plataforma** (sesión con passkey y CSRF). Hay una sola;
generar otra revoca la anterior. Solo permite listar y crear: no borra apps ni da acceso a las que ya
existen. Sí recibe las claves de las que crea, y cada app consume memoria y disco del servidor: trátala
como una credencial de administración.

| Método y ruta | Cuerpo | Respuesta |
|---|---|---|
| `GET /api/v1/apps` | — | Array con `name`, `url` y `running` |
| `POST /api/v1/apps` | `{"name": "miapp", "members": ["ana@example.test"]}` | `201` con `name`, `url`, `oidc_client`, `group`, `key`, `admin_email`, `admin_password` y `warnings` |

`members` es opcional (máximo 20): cuentas que ya existen en Rauthy y que entrarán en el grupo nuevo de la
app. Si alguna no existe, responde `400` y no crea nada. Un nombre en uso o un grupo que se solapa dan `409`.
`key` es la clave de gestión de la app nueva; ni ella ni `admin_password` se vuelven a mostrar. Si algo falla
después de crear la app, no se deshace: aparece en `warnings`.

```sh
export LOBOBASE_PLATFORM_KEY=…      # de forma privada, igual que LOBOBASE_KEY
python3 lobo.py apps
python3 lobo.py crear miapp ana@example.test
```

## MCP

`lobo_mcp.py` es un servidor MCP por stdio, sin dependencias, con las herramientas `listar_apps`, `crear_app`,
`ver_app`, `exportar_esquema`, `aplicar_esquema` y `poner_retornos`. No puede borrar apps ni quitar la
restricción de grupo.

1. Genera la clave de plataforma y guárdala en `~/.config/lobobase/plataforma.env`, con permisos 600:

   ```text
   LOBOBASE_URL=https://panel.example.test
   LOBOBASE_PLATFORM_KEY=…
   ```

2. Regístralo en Claude Code:

   ```sh
   claude mcp add --scope user lobobase -- python3 /ruta/a/LoboBase/lobo_mcp.py
   ```

`crear_app` guarda las claves de la app en `~/.config/lobobase/apps/<app>.env` (600) y devuelve solo la ruta, para
que no queden en la conversación. Para usar las demás herramientas con una app creada en el panel, genera su
clave de gestión y guárdala ahí con `LOBOBASE_URL` y `LOBOBASE_KEY`.

## Rutas de una app

| Método y ruta | Cuerpo | Respuesta |
|---|---|---|
| `GET /api/v1/app` | — | `name`, `url`, `oidc_client`, `redirect_uris`, `group` |
| `GET /api/v1/schema` | — | Array de colecciones exportables |
| `PUT /api/v1/schema` | Array de colecciones | `{"ok": true, "warnings": [...]}` |
| `PUT /api/v1/redirect-uris` | `{"redirect_uris": ["https://example.test/entrada"]}` | Configuración pública de la app |
| `PUT /api/v1/group` | `{"group": "miapp-users"}` o `{"group": null}` | Configuración pública de la app |

### Esquema

Usa el formato de PocketBase 0.40.6 descrito en [datos con IA](datos-con-ia.md).
Se importa siempre mediante `deleteMissing=false`: las colecciones y campos omitidos permanecen.
La importación de PocketBase es transaccional. Enviar el mismo esquema dos veces conserva los
datos y la estructura; PocketBase puede actualizar sus fechas de metadatos. Las vistas cuya
definición enviada ya coincide con la actual no se reimportan, para conservar los identificadores
de columnas que PocketBase regeneraría al guardarlas.

Se exige:

- Un array de 1 a 200 colecciones, con `id`, `name` y `type`. Los tipos `base` y `auth`
  necesitan un array `fields`. Las vistas (`type: "view"`) pueden omitir `fields` y deben
  incluir `viewQuery` como texto no vacío (tampoco puede contener solo espacios).
  Si una vista incluye `fields`, se validan sus campos igual que en los demás tipos.
- `id`, `name` y `type` en cada campo. No se admiten nombres ni ids duplicados dentro de su ámbito.
- No incluir `users`, `_pb_users_auth_`, colecciones de sistema ni nombres o ids que empiecen por `_`.
  Tampoco se pueden eludir estas restricciones renombrando una colección protegida.
- Conservar el id de una colección existente y su tipo. Un campo con el mismo nombre no puede
  cambiar de id ni de tipo; tampoco se puede cambiar de tipo conservando su id y renombrándolo.
- Reglas de acceso de tipo texto o `null`. Por cada regla `""` recibes un aviso individual:
  deja los datos abiertos a internet.

Las consultas `viewQuery` se rechazan si contienen un nombre que empieza por `_`, o los nombres
`sqlite_master` y `sqlite_schema`, sin distinguir mayúsculas/minúsculas. Se comprueban nombres
sin delimitar y entre comillas simples/dobles, backticks o corchetes, también en consultas
anidadas, joins y nombres cualificados. Se ignoran comentarios SQL; por precaución el filtro
puede rechazar también columnas, alias o literales con esos nombres.

**Esta lista de rechazo no es un sandbox SQL completo.** No analiza toda la semántica de SQLite
ni garantiza impedir todos los accesos indirectos a información sensible. Revisa las consultas
y las reglas antes de aplicarlas. El filtro afecta a nuevas aplicaciones del esquema mediante
esta API; no elimina ni corrige vistas ya existentes. Trata la clave como acceso administrativo
a la app, no como una credencial segura para ejecutar SQL de terceros sin confianza.

El resto de restricciones de campos, reglas, relaciones e índices las comprueba PocketBase.
El esquema exportado excluye las colecciones protegidas; de las colecciones `auth` propias
solo incluye estructura y reglas, sin configuración OAuth ni secretos de tokens. No exporta registros.

Cada lectura o aplicación de esquema crea un superusuario temporal propio, aleatorio y distinto de
`PB_ADMIN_EMAIL`. Se elimina al terminar, incluso si falla la autenticación o la importación.
Las pestañas del panel (no esta API) usan otra sesión de PocketBase que se reutiliza entre peticiones y se cierra a los 45 segundos sin uso; la API de gestión sigue borrando la suya al terminar. La operación continúa si se desconecta el cliente. Si Docker impide limpiar, responde con error y
queda un diario pendiente; se reintenta al arrancar y antes del siguiente acceso al esquema.
La contraseña temporal nunca se persiste. Un fallo de Docker o la parada abrupta del proceso puede
retrasar la limpieza hasta que vuelva a estar disponible.

### Retornos y orígenes

El PUT sustituye los retornos propios del proyecto. Conserva siempre `URL_APP/` y
`URL_APP/api/oauth2-redirect`, aunque envíes una lista vacía. Máximo 32 direcciones adicionales,
2048 caracteres por dirección. Solo HTTPS o HTTP con host exactamente `localhost`;
sin comodines, credenciales, fragmentos ni espacios. No se admiten esquemas móviles personalizados.

Se añaden los orígenes de los retornos a `allowed_origins`, conservando los que ya existían.
Quitar un retorno no elimina automáticamente un origen configurado anteriormente.
El panel lee el cliente completo de Rauthy, modifica los campos necesarios y vuelve a escribirlo:
no cambia secretos, flujos, algoritmos, MFA ni las demás opciones.

### Grupo

`group` configura el **prefijo** de restricción, no un grupo exacto: también permite grupos
que empiecen igual. `null` quita la restricción y permite entrar a cualquier usuario de Rauthy.
El grupo debe existir y sus miembros se administran en Rauthy. Esta API no crea grupos ni
necesita ampliar la clave de API del panel, fijada en el primer arranque.

## Cliente Python

Solo necesita Python 3 y su biblioteca estándar. `LOBOBASE_URL` es la base del panel, sin `/api/v1`.
Configura la clave en tu entorno de forma privada; no la guardes en git ni en un comando compartido.

```sh
export LOBOBASE_URL=https://panel.example.test
# Define LOBOBASE_KEY con la clave obtenida en el panel.
python3 lobo.py app
python3 lobo.py exportar colecciones.json
python3 lobo.py aplicar colecciones.json
python3 lobo.py retornos https://example.test/entrada http://localhost:3000/entrada
python3 lobo.py retornos          # solo quedan los retornos del propio PocketBase
python3 lobo.py grupo miapp-users
python3 lobo.py grupo             # quita la restricción
```

El cliente no sigue redirecciones HTTP para evitar reenviar la clave a otro destino.

## Errores y límites

Los errores tienen la forma `{"error": "mensaje"}`, sin respuestas internas, claves ni contraseñas.

| Estado | Significado |
|---|---|
| `400` | JSON, esquema, grupo o retornos rechazados |
| `401` | Falta la clave, es falsa/revocada o ya no corresponde a la instancia de la app |
| `409` | El nombre de la app ya existe o su grupo se solapa con otro |
| `404` / `405` | Ruta o método fuera de esta API |
| `413` | Cuerpo superior a 1 MiB |
| `429` | Límite alcanzado; `Retry-After: 60` |
| `502` | Fallo de Docker, PocketBase o Rauthy; puede quedar una limpieza pendiente |
| `503` | No se pudo persistir el estado de gestión |

Límites en memoria por ventanas de un minuto: 600 peticiones globales de claves conocidas,
60 intentos con claves desconocidas compartidos y 60 peticiones por clave conocida. Los intentos
con claves desconocidas, incluidos los rechazados con `429`, no consumen el contador global
de las claves conocidas; su límite es independiente. Se reinician con el panel y no
se confía en cabeceras de IP enviadas por el cliente. Todos los cambios usan el mismo candado
que crear y borrar apps. Cada operación de cambio registra una línea con app, acción y resultado,
sin cuerpos, claves, contraseñas ni detalles internos.

## Actualización y copias

Añade el nuevo volumen mediante las versiones actualizadas de `compose.yaml` o `local/compose.yaml`
y reconstruye el panel en tu procedimiento habitual. No regeneres `.env` ni las claves de Rauthy;
no hace falta añadir servicios. La API por app sigue sin crear grupos; para el alta de apps
desde la web, la clave del panel necesita `Groups: read, create, delete` (ver [manual](manual.md#apps)).

`copias.py` descubre los volúmenes del contenedor del panel mediante Docker, por lo que incluye
`panel-data` automáticamente. Restaurar el panel también restaura hashes y revocaciones al momento
de la copia: una clave revocada después podría volver a valer si coincide la instancia Docker.
Tras restaurar, regenera las claves que necesites. Si se recrean los contenedores de apps, sus
identificadores cambian y hay que emitir claves nuevas.

## Verificación

Las pruebas unitarias de Rust se ejecutan sin instalar Rust en el host:

```sh
docker build --target test -t lobobase-panel-test panel
python3 -m unittest discover -s tests -v
```

La workflow `.github/workflows/api.yml` construye la variante `local/` en un runner efímero,
usa Playwright para el login real y ejecuta `tests/integration.py`: autenticación, aislamiento,
rechazos de esquema, fusión repetida con datos, limpieza de superusuarios, persistencia,
rotación/revocación, recuperación del diario tras una interrupción, recreación de una app propia,
retornos/grupos, copias y límites.
No se ejecuta contra el VPS. Para repetirla manualmente usa un Docker exclusivo de pruebas,
con los puertos de `local/` libres, configura `local/` como indica el README e instala Playwright
y Chromium. El script mantiene un registro de sus contenedores para `--cleanup`; no borres
volúmenes de instalaciones existentes. En local no se prueba la passkey exigida en producción.
