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
- Abrir **Administrar** o pulsar el nombre de una app para ver su detalle: **Datos**
  (administrador de PocketBase), **Probar login**, **Borrar**, conexión de tu web y
  generación o revocación de la **clave de gestión**.
- Ir a **Usuarios**, **Grupos** y **Clientes** en Rauthy.

Sin JavaScript, el listado muestra todas las apps y los formularios siguen funcionando.

La sesión del panel se pierde al reiniciarlo; basta con volver a entrar.

## Usuarios y grupos

Los usuarios son comunes a todas las apps y se gestionan en Rauthy. No hay registro público.

**Dar de alta.** *Users → nuevo usuario*, con su correo y nombre. Recibe un mensaje para poner su
contraseña (necesita SMTP).

**Grupos.** Sirven para limitar quién entra en cada app:

1. *Groups:* crea el grupo, por ejemplo `miapp-users`.
2. *Users:* añádelo a cada persona.
3. *Clients → `app-miapp`:* ponlo como restricción de grupo (*restrict group prefix*).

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
letra). Se crean su base de datos, su login y su subdominio con certificado. **Guarda la contraseña
de administrador: solo se muestra una vez.**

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
