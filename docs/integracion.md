# Manual de integración

Para configurar una app desde tu proyecto o una IA, consulta la [API de gestión](api.md).

Cómo conectar tu software con LoboBase. Para el uso diario, ver el [manual](manual.md); para montar
una app web desde cero, [nueva-app.md](nueva-app.md).

Sustituye `DOMINIO`, `auth` y `miapp` por tus valores.

## Qué integración elegir

| Tu caso | Usa |
|---|---|
| Web o móvil que necesita datos y login | [PocketBase](#1-pocketbase-desde-el-cliente) |
| Servidor propio que acompaña a una app | [PocketBase desde tu servidor](#2-desde-tu-servidor) |
| Aplicación que ya sabe hacer login OIDC | [Rauthy directamente](#3-login-directo-con-rauthy-oidc) |
| Proceso sin persona delante que no usa datos de PocketBase | [Credenciales de cliente](#4-servicio-a-servicio) |

## 1. PocketBase desde el cliente

- Base: `https://miapp.apps.DOMINIO`
- SDK oficiales: [JavaScript](https://github.com/pocketbase/js-sdk) y
  [Dart](https://github.com/pocketbase/dart-sdk). Sin SDK, es una API REST.

El login en el navegador está en [nueva-app.md](nueva-app.md#4-programar-la-web).

### Login con redirección o desde un móvil

La ventana emergente no sirve en todos los casos. La alternativa es llevar al usuario a Rauthy y
recibir el código en tu propia dirección:

```js
const redirect = 'https://miapp.DOMINIO/entrar';
const { oauth2 } = await pb.collection('users').listAuthMethods();
const p = oauth2.providers.find((x) => x.name === 'oidc');

// Ida: guarda `p` (state y codeVerifier) y redirige
sessionStorage.setItem('oauth', JSON.stringify(p));
location.href = p.authURL + encodeURIComponent(redirect);

// Vuelta, en /entrar
const saved = JSON.parse(sessionStorage.getItem('oauth'));
const q = new URLSearchParams(location.search);
if (q.get('state') !== saved.state) throw new Error('state no coincide');
await pb.collection('users').authWithOAuth2Code('oidc', q.get('code'), saved.codeVerifier, redirect);
```

**Añade antes esa dirección** a las de retorno del cliente `app-miapp` en Rauthy. El panel solo
registra las del propio PocketBase. En móvil, usa la dirección o el esquema propio de tu app.

### API REST

El token va en la cabecera `Authorization`, sin `Bearer`.

| Operación | Petición |
|---|---|
| Listar | `GET /api/collections/notas/records?page=1&perPage=50&sort=-id` |
| Filtrar | `…/records?filter=(texto~'pan')&expand=owner` |
| Ver | `GET /api/collections/notas/records/ID` |
| Crear | `POST /api/collections/notas/records` |
| Cambiar | `PATCH /api/collections/notas/records/ID` |
| Borrar | `DELETE /api/collections/notas/records/ID` |
| Renovar sesión | `POST /api/collections/users/auth-refresh` |

```bash
curl -H "Authorization: $TOKEN" https://miapp.apps.DOMINIO/api/collections/notas/records
```

Las reglas de cada colección se aplican siempre: una lista sin permiso devuelve vacío, no un error.

Los filtros con datos del usuario se construyen con `pb.filter('texto ~ {:t}', { t })`, nunca
concatenando.

### Ficheros

```js
const nota = await pb.collection('notas').create({ owner, adjunto: fichero }); // File o Blob
const url = pb.files.getURL(nota, nota.adjunto);
```

Quien tenga la URL puede descargar el fichero. Para exigir permiso, marca el campo como
*protected* y pide un token temporal: `pb.files.getURL(nota, nota.adjunto, { token: await pb.files.getToken() })`.

### Tiempo real

```js
const off = await pb.collection('notas').subscribe('*', ({ action, record }) => {});
await off();
```

## 2. Desde tu servidor

### Comprobar quién llama

La web envía su `pb.authStore.token` a tu servidor, y este lo valida contra PocketBase:

```js
const r = await fetch('https://miapp.apps.DOMINIO/api/collections/users/auth-refresh', {
  method: 'POST',
  headers: { Authorization: token },
});
if (!r.ok) throw new Error('No autenticado');
const { record } = await r.json(); // record.id, record.email
```

No te fíes de un identificador de usuario que envíe el navegador: usa el que devuelve esta llamada.

### Actuar en nombre del usuario

Es lo preferible: crea un cliente con su token y las reglas siguen aplicándose.

```js
const pb = new PocketBase(url);
pb.authStore.save(token, null);
```

Crea un cliente por petición; uno compartido mezclaría sesiones.

### Actuar como administrador

Para tareas programadas o avisos de pagos. **Se salta todas las reglas.**

```js
const pb = new PocketBase(process.env.PB_URL);
await pb.collection('_superusers')
  .authWithPassword(process.env.PB_ADMIN_EMAIL, process.env.PB_ADMIN_PASSWORD);
```

Las credenciales van en variables de entorno, nunca en el código ni en la web. Valida tú mismo lo
que llegue de fuera antes de escribirlo.

## 3. Login directo con Rauthy (OIDC)

Para aplicaciones que gestionan sus propios datos.

**Descubrimiento:** `https://auth.DOMINIO/auth/v1/.well-known/openid-configuration` (casi todas las
librerías solo necesitan el emisor, `https://auth.DOMINIO/auth/v1/`, con la barra final).

| Punto | Ruta, bajo `/auth/v1` |
|---|---|
| Autorización | `/oidc/authorize` |
| Token | `/oidc/token` |
| Datos del usuario | `/oidc/userinfo` |
| Claves públicas | `/oidc/certs` |
| Cerrar sesión | `/oidc/logout` |

### Crear el cliente

En *Clients*:

- **Aplicación con servidor:** confidencial, con su secreto.
- **SPA, móvil o escritorio:** público (sin secreto). Para que el navegador pueda pedir el token,
  añade tu dirección a los orígenes permitidos (*allowed origins*).
- Flujo `authorization_code` con **PKCE S256** en ambos casos.
- Direcciones de retorno exactas y, si cierras sesión en Rauthy, también la de *post logout*.
- Restricción de grupo, si no debe entrar cualquiera. El panel lo hace en la pestaña **Acceso** de la
  app; las direcciones de retorno también se cambian ahí.

### Datos que recibes

`sub` (identificador estable), `email`, `email_verified`, `preferred_username`, `given_name`,
`family_name`, `roles` y `groups` (pide el permiso `groups`).

Identifica a las personas por **`sub`**: el correo y el nombre de usuario pueden cambiar. Firma por
defecto con EdDSA; si tu librería no lo admite, elige RS256 en el cliente.

### Ejemplo con Node (`openid-client` 6)

```js
import * as client from 'openid-client';

const config = await client.discovery(
  new URL('https://auth.DOMINIO/auth/v1/'), CLIENT_ID, CLIENT_SECRET);

// Ida
const verifier = client.randomPKCECodeVerifier();
const state = client.randomState();
const url = client.buildAuthorizationUrl(config, {
  redirect_uri: 'https://miapp.DOMINIO/auth/callback',
  scope: 'openid profile email',
  code_challenge: await client.calculatePKCECodeChallenge(verifier),
  code_challenge_method: 'S256',
  state,
}); // guarda verifier y state en una cookie segura y redirige a url

// Vuelta
const tokens = await client.authorizationCodeGrant(config, new URL(req.url, BASE_URL), {
  pkceCodeVerifier: verifier,
  expectedState: state,
});
const user = tokens.claims();
```

### Proteger tu API

Comprueba la firma del token de acceso con las claves de `/oidc/certs`, y además `iss`, `exp` y que
`azp` o `aud` sea tu cliente. Usa una librería de JWT; no lo decodifiques sin verificar.

## 4. Servicio a servicio

Cliente confidencial con el flujo `client_credentials`:

```bash
curl -X POST https://auth.DOMINIO/auth/v1/oidc/token \
  -d grant_type=client_credentials -d client_id=miservicio -d "client_secret=$SECRET"
```

Ese token sirve para **tus** APIs. PocketBase no lo acepta: para sus datos, usa el apartado 2.

## Errores habituales

| Error | Causa probable |
|---|---|
| `Invalid redirect uri` | La dirección no coincide exactamente con la del cliente |
| `Invalid post_logout_redirect_uri` | Falta esa dirección en el cliente |
| Fallo de CORS al pedir el token | Cliente público sin tu origen permitido |
| El emisor no coincide | Falta la barra final |
| Error de algoritmo al validar | Tu librería espera RS256 |
| `403` o `400` al crear registros | La regla *Create* de la colección no se cumple |
| `404` al ver un registro que existe | La regla *View* no te lo permite |

## Seguridad

- Secretos y contraseñas de administrador, solo en el servidor.
- HTTPS siempre; direcciones de retorno sin comodines.
- Reglas de colección probadas con dos usuarios distintos.
