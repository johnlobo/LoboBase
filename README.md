# LoboBase

Suite ligera tipo Firebase: identidad (Rauthy), datos (PocketBase) y un panel en Rust.

Objetivo: medir consumo, probar el login por OIDC y confirmar que las APIs sirven para un panel común.
No toca tu Authentik.

## Requisitos
- Dos subdominios apuntando al VPS, por ejemplo `auth.midominio.com` y `data.midominio.com`.
- Docker con Compose, `openssl`, `curl` y `jq`.
- HTTPS obligatorio (las passkeys no funcionan sin él).

## 1. Arrancar
Copia esta carpeta al VPS y, dentro de ella:

    chmod +x setup.sh check-api.sh
    ./setup.sh auth.midominio.com data.midominio.com yo@midominio.com

Si los puertos 80/443 están libres:

    docker compose --profile caddy up -d --build

Si ya tienes un reverse proxy, usa `docker compose up -d --build` y apunta:
- `auth.midominio.com` → `127.0.0.1:8081`
- `data.midominio.com` → `127.0.0.1:8090`

El proxy debe enviar `X-Forwarded-For` y `X-Forwarded-Proto`. Si el proxy es un contenedor,
conéctalo a la red `lobobase_suite` y apunta a `rauthy:8080` y `pocketbase:8090`.

## 2. Primer acceso
**Rauthy.** La contraseña inicial sale una sola vez en los logs:

    docker compose logs rauthy | grep -i -A2 password

Entra en `https://auth.midominio.com/auth/v1/admin`. Te pedirá registrar una passkey.

**PocketBase.** Crea el superusuario (usa una contraseña larga):

    docker compose exec pocketbase /pb/pocketbase superuser upsert yo@midominio.com 'CONTRASEÑA' --dir=/pb/pb_data

El comando queda en el historial de la shell; cambia luego la contraseña desde el panel
(`https://data.midominio.com/_/`).

## 3. Login de PocketBase con Rauthy
En Rauthy, *Clients → New*:
- ID: `pocketbase-test`, tipo *confidential*, PKCE `S256`.
- Redirect URI: `https://data.midominio.com/api/oauth2-redirect`
- Copia el secreto.

En PocketBase, colección `users` → engranaje → *Options* → *OAuth2* → añadir proveedor **OIDC**:
- Client ID `pocketbase-test` y el secreto.
- Auth URL: `https://auth.midominio.com/auth/v1/oidc/authorize`
- Token URL: `https://auth.midominio.com/auth/v1/oidc/token`
- User info URL: `https://auth.midominio.com/auth/v1/oidc/userinfo`

## 4. Probar las APIs
En Rauthy, *API Keys → New Key*, con caducidad corta y solo estos permisos:
`Users: read`, `Clients: read`, `Groups: read, create, delete`. Genera el secreto y ejecuta:

    ./check-api.sh

## 5. Medir consumo

    docker stats --no-stream

Míralo en reposo y justo después de varios logins (el cifrado de contraseñas usa memoria a ráfagas).

## Desmontar
`docker compose --profile caddy down` conserva los datos; añadiendo `-v` se borran.

## Verificado y sin verificar
La variante `local/` se ha probado: ambas APIs, el login OIDC y el arranque sin SMTP.
La configuración del VPS (dominios, HTTPS, proxy y `check-api.sh`) no se ha arrancado todavía.

## Variante local (localhost)
En `local/`, solo para pruebas en este equipo:

    python setup.py
    docker compose up -d --build
    docker compose exec pocketbase /pb/pocketbase superuser upsert <PB_ADMIN_EMAIL> <PB_ADMIN_PASSWORD> --dir=/pb/pb_data
    python probe.py

Login de prueba en http://localhost:8090/ . Los usuarios y contraseñas de prueba están en `local/.env`.

## Panel (Rust, en `panel/`)
Con la variante local arrancada: http://localhost:8095/ . Se entra con un usuario de Rauthy cuyo
correo esté en `PANEL_ADMINS` (en `local/compose.yaml`).
Antes de arrancarlo por primera vez, crea la imagen de las apps desde `local/`:

    docker compose build pocketbase
    docker build -t suite-local-app:latest -f app.Dockerfile .

«Crear app» registra un cliente en Rauthy, levanta un PocketBase (puertos 8100 en adelante) y
configura el login. Si algo falla, deshace lo creado.

El panel maneja Docker, que equivale a ser root: no lo expongas. Falta, antes del VPS:
dominios en lugar de `localhost`.

«Borrar» elimina la app, sus datos y su cliente en Rauthy; pide escribir el nombre.

`docker compose down` no para las apps creadas; se quitan con `docker rm -f suite-app-<nombre>`.

## Copias de seguridad

    python copias.py crear
    python copias.py listar
    python copias.py restaurar <copia>                       # todo
    python copias.py restaurar <copia> --solo suite-app-X    # solo una app

Se guardan en `backups/` (fuera de git). Cada copia para los servicios unos segundos.
En el VPS: `python3 copias.py --entorno . --proyecto lobobase crear`.

Ten en cuenta:
- Van **sin cifrar** e incluyen las claves de Rauthy y todos los datos.
- Una copia en el mismo disco no protege de perder el servidor: llévala a otro sitio.
- No son automáticas ni se borran las antiguas.
- Si borraste una app desde el panel, restaura su contenedor **y** `suite-local-rauthy-1`
  (los usuarios de Rauthy vuelven al momento de la copia).
