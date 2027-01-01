# LoboBase

Suite ligera tipo Firebase: identidad ([Rauthy](https://github.com/sebadob/rauthy)), datos
([PocketBase](https://pocketbase.io), uno por app) y un panel en Rust que crea y borra apps. Cada app nueva recibe un grupo de usuarios propio,
inicialmente vacío y exigido para entrar.

| Carpeta / fichero | Qué es |
|---|---|
| `panel/` | El panel |
| `docs/api.md` | API para crear y configurar apps, cliente Python y MCP |
| `lobo.py`, `lobo_mcp.py` | Cliente de la API y servidor MCP |
| `docs/manual.md` | Manual de uso |
| `docs/api-guia.md` | Guía práctica de la API de gestión |
| `docs/integracion.md` | Manual de integración: SDK, API REST y OIDC |
| `docs/nueva-app.md` | Guía para crear una aplicación nueva |
| `docs/datos-con-ia.md` | Cómo pedir a una IA las colecciones y los datos de prueba |
| `pocketbase/` | Imagen de las apps (lleva una página de prueba de login) |
| `rauthy/` | Configuración de Rauthy, sin secretos |
| `compose.yaml`, `setup.py` | Servidor |
| `local/` | Pruebas en este equipo, en `localhost` |
| `copias.py` | Copias de seguridad |

## Despliegue con GitHub Actions

Al **publicar una Release** (`.github/workflows/release.yml`) se construyen y suben a ghcr.io
`johnlobo/lobobase-panel` y `johnlobo/lobobase-app` (tags `<versión>` y `latest`) y se despliega por SSH,
igual que LinkSafe o go-shortener. `compose.yaml` usa esas imágenes (`build:` queda para construir en local).

    git tag v1.0.0 && git push origin v1.0.0     # y publicar la Release en GitHub

En el servidor: la clave de despliegue lleva `command="/home/ubuntu/bin/deploy-app lobobase"`, y
`deploy-app` debe aceptar `lobobase` (servicio `panel`) y ejecutar `post-deploy`, que hace
`docker pull ghcr.io/johnlobo/lobobase-app:latest`. Secrets del repo: `SSH_HOST`, `SSH_PORT`, `SSH_USER`,
`SSH_PRIVATE_KEY`. Las dos imágenes deben ser públicas en ghcr (el servidor no hace login).
Rauthy no se toca: solo cambia con `compose.yaml`.

## Servidor (con Caddy en contenedor)

**1. DNS.** Registros A hacia el VPS: `auth.DOMINIO`, `panel.DOMINIO` y `*.apps.DOMINIO`.

**2. Código.** En tu equipo (PowerShell), desde esta carpeta:

    git archive --format=tar.gz -o lobobase.tar.gz HEAD
    scp lobobase.tar.gz usuario@vps:

En el VPS:

    mkdir lobobase && tar xzf lobobase.tar.gz -C lobobase && cd lobobase

**3. Arrancar** (necesita Docker con Compose y `python3`):

    python3 setup.py DOMINIO tu@correo.com      # admite --auth, --panel y --apps
    docker compose --profile build build
    docker compose up -d

**4. Caddy.** En el `compose` de tu Caddy, añade la red y el fichero:

    services:
      caddy:
        networks: [default, lobobase]     # conserva las que ya tenga
        volumes:
          - /ruta/a/lobobase/caddy/lobobase.caddy:/etc/caddy/lobobase.caddy:ro
    networks:
      lobobase:
        external: true

En tu `Caddyfile`, arriba del todo, el contenido de `caddy/global.caddy` (si ya tienes un bloque
global `{ }`, mete `on_demand_tls` dentro), y en cualquier otra parte:

    import /etc/caddy/lobobase.caddy

Recrea Caddy con `docker compose up -d`.

**5. Primer acceso.** La contraseña inicial sale una sola vez en los logs:

    docker compose logs rauthy | grep -A4 -i 'first-time'

Entra en `https://auth.DOMINIO/auth/v1/account`, cámbiala y **registra una passkey** (el panel
la exige). Después entra en `https://panel.DOMINIO`.

### Antes de poner datos reales
- El panel maneja Docker: equivale a ser root en el servidor.
- El administrador de cada app (`/_/`) queda accesible desde internet; usa contraseñas largas.
- Sin SMTP, Rauthy no puede invitar usuarios ni recuperar contraseñas (añade `SMTP_URL`,
  `SMTP_USERNAME`, `SMTP_PASSWORD` y `SMTP_FROM` al `.env`).
- Las copias no son automáticas.

## Copias de seguridad

    python3 copias.py --entorno . --proyecto lobobase crear      # servidor
    python copias.py crear                                       # local
    python copias.py listar
    python copias.py restaurar <copia> [--solo suite-app-X]

En el servidor, `listar` y `restaurar` llevan las mismas opciones `--entorno` y `--proyecto`.
Se guardan en `backups/`. Cada copia para los servicios unos segundos. Van **sin cifrar** e
incluyen las claves; llévalas fuera del servidor.

Diaria, conservando 7 (con `crontab -e` en el servidor):

    30 3 * * * cd $HOME/docker/lobobase && /usr/bin/python3 copias.py --entorno . --proyecto lobobase crear --conservar 7 >> copias.log 2>&1
 Si borraste una app desde el panel, restaura
su contenedor y el de Rauthy (los usuarios vuelven al momento de la copia).

## Local

Desde `local/`:

    python setup.py
    docker compose build pocketbase
    docker compose up -d --build
    docker compose exec pocketbase /pb/pocketbase superuser upsert <PB_ADMIN_EMAIL> <PB_ADMIN_PASSWORD> --dir=/pb/pb_data
    python probe.py
    python ensayo_acceso.py        # escrituras de la pestaña Acceso contra el Rauthy local

Panel en http://localhost:8095/ ; usuario y contraseña de prueba en `local/.env`.

## Ensayo del servidor en local

    python setup.py lobobase.localhost admin@example.test --ensayo
    docker compose --env-file ensayo/.env -f compose.yaml -f compose.ensayo.yaml -p lobobase --profile build build
    docker compose --env-file ensayo/.env -f compose.yaml -f compose.ensayo.yaml -p lobobase up -d

Panel en http://panel.lobobase.localhost:8880/ . Va sin HTTPS ni segundo factor.

## Licencia

[MIT](LICENSE). Rauthy (Apache-2.0) y PocketBase (MIT) tienen las suyas.
