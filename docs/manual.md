# Manual de uso de LoboBase

Para configurar una app desde tu proyecto o una IA, consulta la [API de gestión](api.md).

LoboBase es una suite ligera tipo Firebase para un servidor propio:

| Pieza | Para qué | Dirección |
|---|---|---|
| **Panel** | Crear y borrar apps | `https://panel.DOMINIO` |
| **Rauthy** | Usuarios, grupos y login | `https://auth.DOMINIO/auth/v1/admin` |
| **PocketBase** (uno por app) | Datos, ficheros y API | `https://miapp.apps.DOMINIO/_/` |

Cambia `DOMINIO` por el tuyo. `auth`, `panel` y `apps` son los nombres por defecto; si elegiste
otros al instalar, usa los tuyos. La instalación está en el [README](../README.md).

Índice: [El panel](#el-panel) · [Usuarios y grupos](#usuarios-y-grupos) · [Apps](#apps) ·
[Conectar otras aplicaciones](#conectar-otras-aplicaciones) · [Copias](#copias-de-seguridad) ·
[Mantenimiento](#mantenimiento) · [Problemas frecuentes](#problemas-frecuentes)

## El panel

Entra con tu usuario de Rauthy. Exige **segundo factor** (passkey) y solo admite los correos de
`PANEL_ADMINS`. Desde él puedes:

- Ver las apps en una tabla y si están en marcha o paradas. Buscar por nombre, filtrar por
  estado, ordenar y recorrer el listado por páginas (15 apps por página).
- **Crear** una app.
- Abrir **Administrar** o pulsar el nombre de una app para ver su detalle, que tiene pestañas:
  **Conexión** (dirección, ejemplo de código y **clave de gestión**), **Acceso**, **Usuarios**,
  **Apariencia**, **Colecciones**, **Registros**, **Actividad** y **Avanzado**. Se explican abajo.
- Ir a **Usuarios**, **Grupos** y **Clientes** en Rauthy (enlaces del lateral).

**Un solo sitio para cada app.** Todo lo habitual se hace en las pestañas, con la misma cuenta del
panel, sin entrar en Rauthy ni en PocketBase:

| Pestaña | Qué hace |
|---|---|
| Acceso | Elegir el grupo que da acceso a la app, ver y cambiar quién lo tiene y las direcciones de retorno |
| Usuarios | Invitar a alguien (recibe un correo para poner su contraseña), desactivar o reactivar cuentas y ver las cuentas de la app sin acceso |
| Apariencia | Nombre, dirección, logo, favicon y colores de la pantalla de login de la app |
| Colecciones | Ver el esquema, **ver el plan de cambios** antes de aplicarlo y aplicarlo. Nunca borra colecciones ni campos |
| Registros | Ver, buscar, crear, editar y borrar registros de las colecciones `base`. Las vistas se ven pero no se editan |
| Actividad | Quién hizo qué en esa app: acceso, usuarios, apariencia, esquema, registros y claves |
| Avanzado | Enlaces a PocketBase y Rauthy, para depurar |

Dos avisos:

- En **Registros** el panel actúa como superusuario de la app: las reglas de acceso de la colección
  **no se aplican** a lo que ves o cambias. Cada alta, edición y borrado queda en Actividad.
- Los cambios de esquema desde el panel solo añaden y modifican. Para borrar una colección o un
  campo usa PocketBase desde **Avanzado**.

**Apariencia.** Da identidad propia al login de cada app. Todo se guarda en su cliente de Rauthy; el
panel no conserva copia.

- **Nombre visible y dirección.** El nombre es el título del login (por defecto, el de la app) y la
  dirección añade un enlace para volver a ella. No cambian el nombre interno ni los retornos.
- **Logo y favicon.** PNG, JPEG o SVG de hasta 2 MB. El logo necesita 84 píxeles de alto como mínimo
  y admite proporciones de hasta 4:1.
- **Colores.** Se eligen el principal y los fondos de los temas claro y oscuro; el panel calcula el
  resto para que los textos y el botón se lean bien (contraste 4,5:1 como mínimo). Por eso el color
  principal puede quedar algo más claro u oscuro que el elegido. Guardar sustituye los colores
  ajustados a mano en Rauthy.

Solo aparecen las apps creadas en LoboBase. Otros clientes, y el tema por defecto (cliente `rauthy`),
se cambian en Rauthy: **Clients → Branding**. Quien ya tiene la sesión abierta puede entrar sin ver
esta pantalla.

**Actividad.** Se guarda en `actividad.jsonl` del volumen del panel (rotado al llegar a 1 MiB, se
conservan dos ficheros), y también sale por `docker compose logs panel`. Anota fecha, administrador,
acción y sobre qué, sin contenidos de registros, contraseñas ni claves. Los cambios hechos con la
clave de gestión figuran como «clave de gestión».

**Ocultar las interfaces nativas.** Cuando las pestañas te basten, pon `PANEL_HIDE_NATIVE=1` en `.env`
y ejecuta `docker compose up -d panel`. Se ocultan los enlaces a PocketBase y a Rauthy y la pestaña
Avanzado. No es una medida de seguridad: las direcciones siguen existiendo en internet. Si lo
activas y necesitas Rauthy (por ejemplo, para ampliar los derechos de la clave del panel), entra
directamente en `https://auth.DOMINIO/auth/v1/admin`.

Sin JavaScript, el listado muestra todas las apps y los formularios siguen funcionando.

La sesión del panel se pierde al reiniciarlo; basta con volver a entrar.

Las operaciones del panel muestran un indicador de progreso con el nombre de la acción:
crear o borrar apps, claves, usuarios y grupos, guardar acceso y retornos, preparar o aplicar
esquemas y guardar o borrar registros. También aparece al cargar secciones y buscar registros.
Mientras se espera, el panel bloquea nuevos envíos para evitar duplicados. Al terminar o volver
con el historial, se recupera la interacción. «Ver aplicaciones» permite consultar el panel;
no cancela una operación ya iniciada. Sin JavaScript, los formularios siguen funcionando.

## Usuarios y grupos

Los usuarios son comunes a todas las apps y viven en Rauthy; el panel los gestiona por ti desde la
pestaña **Usuarios** de cada app. No hay registro público.

**Dar de alta.** En la pestaña **Usuarios** de la app, escribe su correo e invítale (con acceso a esa
app si lo marcas). Recibe un mensaje para poner su contraseña (necesita SMTP). También se puede
hacer en Rauthy: *Users → nuevo usuario*.

**Crear con contraseña inicial.** Si la persona no puede esperar al correo, usa **Crear con
contraseña** en la misma pestaña. El panel genera una contraseña (por ejemplo `Xk4m-9PqW-…`), te la
muestra **una sola vez** y no la guarda: ni en el panel ni en Actividad. Entrégasela por un canal
seguro. Detalles:

- La cuenta puede entrar de inmediato, pero su correo queda **sin verificar**.
- La contraseña caduca a los 180 días; la persona puede cambiarla en su cuenta de Rauthy.
- Con SMTP activo, Rauthy envía igualmente su aviso de alta con el enlace.
- Nombre y apellido se rellenan con valores provisionales (la parte local del correo y «Usuario»),
  porque Rauthy los exige; se pueden editar en Rauthy.
- Si algo falla a medias, la cuenta puede haberse creado sin contraseña: el panel lo avisa y la
  persona puede usar el enlace del correo.

**Grupos.** Al crear una app se crea automáticamente `<nombre>-users`, vacío, y se exige ese
grupo para entrar. Añade a las personas desde **Acceso**; el administrador del panel tampoco
se añade automáticamente. Las apps existentes mantienen su configuración. En la pestaña **Acceso**:

1. Si el grupo no existe, créalo con **Crear grupo** (propone `miapp-users`; puede dejarlo ya como
   grupo exigido de la app). Los grupos solo se pueden borrar en Rauthy.
2. Elige el grupo que se exige (si no lo hiciste al crearlo).
3. Añade a cada persona al grupo desde la propia pestaña.

Equivale a poner el grupo como restricción del cliente `app-miapp` (*restrict group prefix*) y
añadirlo a cada usuario en Rauthy, que sigue siendo posible.

Sin restricción, **cualquier usuario puede entrar en cualquier app**. La restricción es por
prefijo: también entra quien tenga un grupo que empiece igual.

**Quitar el acceso.** Retira el grupo o desactiva el usuario. Las sesiones ya abiertas en una app
pueden seguir hasta que caduquen; para cortarlas, borra o bloquea su registro en la app.

**Tu cuenta** (contraseña y passkeys): `https://auth.DOMINIO/auth/v1/account`.

**Otro administrador del panel.** Dale de alta en Rauthy, que registre una passkey, añade su correo
a `PANEL_ADMINS` en `.env` (separados por comas) y ejecuta `docker compose up -d panel`. Será
administrador del panel, que equivale a controlar el servidor.

## Apps

**Crear.** En el panel, escribe un nombre (2 a 30 letras minúsculas, números o guiones; empieza por
letra). Se crean su base de datos, su login, el grupo vacío `<nombre>-users` exigido para entrar
y su subdominio con certificado. **Guarda la contraseña de administrador: solo se muestra una vez.**

Si la creación falla, se intenta deshacer también el grupo recién creado. No se reutiliza ningún
grupo cuyo nombre se solape con el nuevo, para no heredar miembros ni introducir accesos cruzados
por la restricción de prefijo. Si borraste
una app y conservaste su grupo, revísalo en Rauthy antes de recrearla con el mismo nombre; no se
elimina automáticamente al borrar una app porque puede estar usado en otros sitios.

**Permisos de la clave del panel.** Necesita `Groups: read, create, delete` para crear el grupo y
limpiarlo si falla el alta. `setup.py` los incluye para instalaciones nuevas. En una instalación
existente, amplía los derechos de la clave `panel` desde la administración de claves de API de
Rauthy. El bootstrap solo se aplica en el primer arranque: cambiar `.env` o ejecutar de nuevo
`setup.py` no actualiza la clave existente. No regeneres las claves de cifrado.

**Trabajar con ella.**

- [Crear una aplicación nueva](nueva-app.md): datos, reglas, código de la web y publicación.
- [Datos de prueba con una IA](datos-con-ia.md): colecciones y usuarios sin instalar nada.

**Contraseña de administrador perdida.** En el servidor:

    docker exec suite-app-miapp /pb/pocketbase superuser upsert tu@correo NUEVA_CONTRASEÑA --dir=/pb/pb_data

**Parar o arrancar una app** (el panel no lo hace todavía):

    docker stop suite-app-miapp
    docker start suite-app-miapp

**Borrar.** En el panel, *Borrar* y escribe el nombre. Elimina el login, la base de datos y **todos
sus datos**; solo se recuperan desde una copia anterior.

## Conectar otras aplicaciones

Cualquier aplicación con login OIDC puede usar Rauthy, sin PocketBase. Los detalles técnicos están en el
[manual de integración](integracion.md).

1. *Clients → nuevo cliente:* confidencial, con la dirección de retorno que indique la aplicación.
2. En la aplicación:

   | Ajuste | Valor |
   |---|---|
   | Emisor (*issuer*) | `https://auth.DOMINIO/auth/v1/` (con la barra final) |
   | Identificador y secreto | los del cliente |
   | Permisos (*scopes*) | `openid profile email` |

3. Si al cerrar sesión aparece `Invalid post_logout_redirect_uri`, añade al cliente la dirección a
   la que quiere volver (*post logout redirect URI*).
4. Algunas aplicaciones solo aceptan firmas **RS256**: cámbialo en el cliente.

Al migrar desde otro proveedor, mira con qué dato identifica la aplicación a cada persona. Si es el
nombre de usuario (`preferred_username`), en Rauthy es el correo salvo que se indique otro, y puede
que haya que reasignar datos.

## Copias de seguridad

Cada copia incluye Rauthy y todas las apps. Se ejecutan en el servidor, desde la carpeta de
LoboBase:

    python3 copias.py --entorno . --proyecto lobobase crear
    python3 copias.py --entorno . --proyecto lobobase listar
    python3 copias.py --entorno . --proyecto lobobase restaurar 20260131-033000

Para restaurar solo una app: añade `--solo suite-app-miapp` al final. Si la habías borrado desde el
panel, restaura también Rauthy (`--solo lobobase-rauthy-1 --solo suite-app-miapp`); ten en cuenta
que **todos los usuarios y grupos** vuelven al estado de la copia.

- Restaurar **sustituye** los datos actuales y pide confirmación.
- Los servicios se paran unos segundos mientras se copia.
- Las copias quedan en `backups/`, **sin cifrar y con las claves dentro**.
- Para programar una diaria, ver el [README](../README.md#copias-de-seguridad).

**Una copia que solo está en el servidor se pierde con él.** Cifra y saca fuera las que importen.

## Mantenimiento

**Estado y registros:**

    docker compose ps
    docker compose logs --tail 50 rauthy
    docker compose logs --tail 50 panel
    docker logs --tail 50 suite-app-miapp

**Actualizar LoboBase.** Haz antes una copia. En tu equipo, desde el repositorio:

    git pull
    git archive --format=tar.gz -o lobobase.tar.gz HEAD
    scp lobobase.tar.gz usuario@servidor:

En el servidor:

    tar xzf lobobase.tar.gz -C carpeta-de-lobobase && cd carpeta-de-lobobase
    docker compose --profile build build
    docker compose up -d

`.env`, `bootstrap/`, `caddy/` y `backups/` no se tocan. No vuelvas a ejecutar `setup.py`.

**Las apps ya creadas conservan su imagen de PocketBase**: una versión nueva solo afecta a las que
crees después. Todavía no hay una orden para actualizarlas.

**Claves.** El fichero `.env` del servidor contiene las claves de cifrado de Rauthy. Sin ellas sus
datos no se pueden leer: no lo borres ni lo regeneres.

## Problemas frecuentes

| Qué pasa | Qué mirar |
|---|---|
| No puedo entrar en una app | ¿Tiene el usuario el grupo que pide el cliente `app-<nombre>`? |
| El panel rechaza mi usuario | Correo en `PANEL_ADMINS`, correo verificado y passkey registrada |
| Una app nueva da error de certificado | Que el panel esté en marcha: autoriza los certificados. Espera un minuto |
| El subdominio de una app da error | `docker ps -a`: ¿existe `suite-app-<nombre>` y está en marcha? |
| No llegan los correos | Ajustes `SMTP_*` en `.env` y `docker compose logs rauthy` |
| La web no puede entrar | La ventana emergente se bloquea si `authWithOAuth2` no sale de un clic |
| Entro sin que pida contraseña | La sesión de Rauthy sigue abierta; es lo normal |

## Lo que conviene saber

- El panel maneja Docker: quien lo controle, controla el servidor.
- El administrador de cada app (`/_/`) está accesible desde internet: usa contraseñas largas.
- LoboBase no publica tu web: cada una va en su propio contenedor.
