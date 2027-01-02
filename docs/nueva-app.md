# Crear una aplicación nueva con LoboBase

Para configurar una app desde tu proyecto o una IA, consulta la [API de gestión](api.md).

LoboBase da a cada app su **base de datos** (un PocketBase propio) y el **login** (Rauthy, común a
todas). La web y, si hace falta, su servidor son cosa tuya.

En esta guía, cambia estos valores por los tuyos:

| Valor | Significado | Por defecto |
|---|---|---|
| `DOMINIO` | Tu dominio | |
| `ID` | Dirección del login | `auth.DOMINIO` |
| `PANEL` | Dirección del panel | `panel.DOMINIO` |
| `miapp` | Nombre de la app | |

Cada app queda en `https://miapp.apps.DOMINIO` (base de datos y API).

## 1. Crear la app

También puedes crearla sin entrar en el panel, [por API o MCP](api.md#crear-apps-clave-de-plataforma).

1. Entra en `https://PANEL` y crea la app. Nombre: de 2 a 30 caracteres, minúsculas, números y
   guiones, empezando por letra.
2. **Guarda la contraseña de administrador**: solo se muestra una vez.
3. En **Acceso**, añade al grupo `miapp-users` a quienes deban entrar (también a ti si quieres
   probar el login). Después abre `https://miapp.apps.DOMINIO/`.

El panel crea el grupo vacío `miapp-users`, lo exige en el cliente `app-miapp` de Rauthy y
configura el login en PocketBase. Solo se entra
con Rauthy: no hay contraseñas propias de la app ni registro público.

## 2. Decidir quién puede entrar

Las apps nuevas ya exigen su grupo `miapp-users`, inicialmente vacío: ser administrador del
panel no añade a nadie automáticamente. En la pestaña **Acceso**, añade al grupo a quien deba entrar.
Puedes elegir otro grupo exigido o crear uno adicional desde esa pestaña.

Las apps anteriores mantienen su configuración. Si una app no tiene restricción, **cualquier
usuario de Rauthy puede entrar**; puedes limitarla eligiendo un grupo en **Acceso**.

La restricción es por **prefijo**: también entra quien tenga un grupo que empiece igual.

Para dar de alta a alguien, usa la pestaña **Usuarios**: escribe su correo e invítale. Recibirá un
correo para poner su contraseña (necesita SMTP configurado). Si no marcas el acceso, la invitación
no le da entrada a esta app hasta que lo añadas en **Acceso**.

## 3. Definir los datos

Puedes hacerlo a mano o [pedírselo a una IA](datos-con-ia.md).

**Desde el panel.** En la pestaña **Colecciones** pega el esquema en JSON: primero te muestra el
plan de cambios y, si te cuadra, lo aplicas. Solo añade y modifica; no borra nada. En **Registros**
puedes ver, crear, editar y borrar datos para probar.

**En PocketBase.** Si prefieres su interfaz, en `https://miapp.apps.DOMINIO/_/` (pestaña
**Avanzado**), con la contraseña del paso 1:

1. Crea las colecciones. Para datos de cada usuario, añade un campo `owner` de tipo *relation*
   hacia `users`.
2. Escribe las **reglas de API**. Sin ellas los datos solo los ve el administrador. Vacío no es lo
   mismo que bloqueado: **una regla vacía deja la colección abierta a todo internet**.

Reglas típicas para que cada usuario vea y toque solo lo suyo:

| Regla | Valor |
|---|---|
| List, View, Delete | `owner = @request.auth.id` |
| Create | `@request.auth.id != "" && @request.body.owner = @request.auth.id` |
| Update | `owner = @request.auth.id && (@request.body.owner:isset = false \|\| @request.body.owner = @request.auth.id)` |

No cambies en `users` la regla *Create* (`@request.context = 'oauth2'`) ni actives el login con
contraseña: abrirías el registro a cualquiera.

3. Exporta el esquema (**Settings → Export collections**) y guarda el JSON en el git del proyecto.
   Repítelo cada vez que cambies colecciones o reglas.

## 4. Programar la web

    npm install pocketbase

```js
import PocketBase from 'pocketbase';

const pb = new PocketBase('https://miapp.apps.DOMINIO');

// Entrar. Llámalo directamente desde el clic de un botón: abre una ventana emergente.
await pb.collection('users').authWithOAuth2({ provider: 'oidc' });

// Usuario actual
pb.authStore.isValid;
pb.authStore.record;

// Datos
await pb.collection('notas').create({ texto: 'hola', owner: pb.authStore.record.id });
const notas = await pb.collection('notas').getFullList({ sort: '-created' });

// Cambios en tiempo real
await pb.collection('notas').subscribe('*', (e) => console.log(e.action, e.record));

// Salir
pb.authStore.clear();
```

- `created` y `updated` solo existen si añades esos campos (*autodate*) a la colección.
- La sesión se guarda en el navegador. Al arrancar, renuévala con
  `await pb.collection('users').authRefresh()`.
- `authStore.clear()` cierra la sesión de tu app, no la de Rauthy: al volver a entrar puede que no
  pida la contraseña.
- Puedes desarrollar en `localhost` contra la app del servidor. Si no quieres mezclar datos de
  prueba, crea una segunda app `miapp-dev`.

## 5. Publicar la web

La web va en su propio contenedor y con su propio nombre; `miapp.apps.DOMINIO` es solo para la base
de datos. No copies ficheros dentro del contenedor de PocketBase: se pierden al recrearlo.

Ejemplo para una web estática ya compilada en `dist/`, con Caddy en una red llamada `proxy`.
`compose.yml`:

```yaml
services:
  miapp-web:
    image: nginx:alpine
    container_name: miapp-web
    restart: unless-stopped
    volumes:
      - ./dist:/usr/share/nginx/html:ro
    networks: [proxy]
    mem_limit: 64m

networks:
  proxy:
    external: true
```

En el `Caddyfile`:

```
miapp.DOMINIO {
	reverse_proxy miapp-web:80
}
```

Si las rutas las gestiona el navegador (SPA), configura nginx para que sirva `index.html` en las
rutas desconocidas.

## Si necesitas código en el servidor

Para claves secretas, pagos o tareas programadas, crea tu propio contenedor; no lo metas en el
navegador. Para saber quién llama, la web envía `pb.authStore.token` y tu servidor lo comprueba:

```js
const r = await fetch('https://miapp.apps.DOMINIO/api/collections/users/auth-refresh', {
  method: 'POST',
  headers: { Authorization: token },
});
if (!r.ok) throw new Error('No autenticado');
const { record } = await r.json();
```

## Antes de usarla de verdad

- [ ] Todas las colecciones tienen reglas revisadas; prueba con dos usuarios distintos.
- [ ] El acceso está limitado por grupo, si la app no es para todos.
- [ ] El esquema exportado está en git.
- [ ] La contraseña de `/_/` está guardada (ese administrador es accesible desde internet).
- [ ] Ha pasado al menos una copia diaria desde que la creaste. Las apps nuevas se incluyen solas,
      pero las copias se quedan en el servidor mientras no las saques fuera.

## Borrar la app

Desde el panel. Elimina el cliente de Rauthy, el contenedor y **los datos**. La web, su bloque de
Caddy y el grupo los quitas tú.
