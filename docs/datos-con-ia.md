# Generar con una IA los datos de una app de LoboBase

Para configurar una app desde tu proyecto o una IA, consulta la [API de gestión](api.md).

Para probar una app no hace falta instalar PocketBase. Pide a una IA estos dos ficheros y cárgalos
en tu app ya creada en el panel (ver [nueva-app.md](nueva-app.md)):

| Fichero | Contiene | Cómo se carga |
|---|---|---|
| `pb/colecciones.json` | Colecciones, campos, reglas e índices | Administrador de PocketBase |
| `pb/datos.mjs` | Usuarios y datos de prueba | `node pb/datos.mjs` |

Formato probado con PocketBase 0.40.6.

## Qué pedirle a la IA

Dale este documento completo y añade:

> Genera `pb/colecciones.json` y `pb/datos.mjs` siguiendo este documento.
> Mi app: *(qué hace, qué guarda, quién puede ver y cambiar cada cosa)*.

Si la app ya tiene colecciones, dale también su exportación actual
(**Settings → Export collections**) para que conserve los identificadores.

## Cargarlos (para ti)

**Colecciones.** En `https://miapp.apps.DOMINIO/_/`:

1. **Settings → Import collections → Load from JSON file** (o pega el contenido).
2. **Activa «Merge with the existing collections».** Viene desactivado y, así, el importador marca
   para **borrar** todo lo que no esté en el fichero, con sus datos.
3. **Review**: comprueba que no aparece nada como *Deleted* y que están todos los campos.
4. **Confirm and import**. Si da un error, pégaselo tal cual a la IA.

**Usuarios y datos.** Necesitas Node 18 o posterior. En la carpeta del proyecto (PowerShell):

```powershell
npm install pocketbase
```

```powershell
$env:PB_URL = "https://miapp.apps.DOMINIO"
$env:PB_ADMIN_EMAIL = "tu@correo"
$env:PB_ADMIN_PASSWORD = Read-Host "Contraseña de administrador de la app"
$env:OWNER_EMAIL = "tu@correo"
node pb/datos.mjs
```

`OWNER_EMAIL` es tu correo en Rauthy: parte de los datos queda a tu nombre para que la veas al
entrar en la app. (PocketBase enlaza el usuario por el correo; este paso concreto no está probado.)

Hazlo en una app de pruebas (por ejemplo `miapp-dev`), no en la que tenga datos reales.

---

# Instrucciones para la IA

## Contexto

- Backend: PocketBase 0.40.6, uno por app. Se importa en una instancia que ya existe.
- El login es solo por OIDC (Rauthy). La colección `users` ya está configurada.
- `users` tiene el id `_pb_users_auth_` y los campos `id`, `email`, `name`, `avatar`, `verified`.

## `pb/colecciones.json`

Un array JSON de colecciones. Reglas obligatorias:

1. **No incluyas `users`** ni colecciones que empiecen por `_`. Si hacen falta más datos de cada
   persona, crea una colección `perfiles` con un campo `owner` único.
2. Cada colección lleva `id` (`pbc_<nombre>`), `name`, `type: "base"`, las cinco reglas, `fields`
   e `indexes`.
3. **Cada campo lleva un `id` único** (`f_<coleccion>_<campo>`). Sin él, el importador descarta
   campos sin avisar.
4. **Nunca cambies el `id`** de una colección o campo que ya exista, ni al renombrarlo: un id nuevo
   borra los datos del anterior.
5. No declares el campo `id` de los registros; lo añade PocketBase.
6. `created` y `updated` no existen solos: decláralos como `autodate`.
7. Una colección va en el array **después** de aquellas a las que apunta.

### Tipos de campo

| `type` | Opciones habituales |
|---|---|
| `text` | `required`, `min`, `max`, `pattern` |
| `number` | `required`, `onlyInt`, `min`, `max` |
| `bool` | (con `required: true` solo admite `true`) |
| `email`, `url` | `required` |
| `editor` | texto HTML |
| `date` | `required` |
| `autodate` | `onCreate`, `onUpdate` |
| `select` | `values` (lista), `maxSelect` |
| `json` | `maxSize` |
| `file` | `maxSelect`, `maxSize` (bytes), `mimeTypes`, `protected` |
| `relation` | `collectionId`, `maxSelect`, `required`, `cascadeDelete` |

Índices: sentencias SQL, por ejemplo `CREATE UNIQUE INDEX idx_x ON tabla (a, b)`.

### Reglas de acceso

`listRule`, `viewRule`, `createRule`, `updateRule`, `deleteRule`:

- `null`: solo el administrador.
- `""`: **cualquiera en internet**. No lo uses salvo que se pida expresamente.
- Una expresión: quien la cumpla.

Sintaxis: `=`, `!=`, `~` (contiene), `>`, `<`, `&&`, `||`, paréntesis. Se puede seguir una relación
(`lista.owner`). `@request.auth.id` es quien llama (vacío si no ha entrado).
`@request.body.campo:isset` indica si la petición intenta escribir ese campo.

Comprueba en cada `createRule` y `updateRule` que nadie pueda crear cosas a nombre de otro, colgar
registros de algo ajeno ni cambiar de dueño.

## `pb/datos.mjs`

Un módulo de Node que usa el SDK `pocketbase`. Requisitos:

- Lee `PB_URL`, `PB_ADMIN_EMAIL`, `PB_ADMIN_PASSWORD` y `OWNER_EMAIL` del entorno. **No escribas
  credenciales en el fichero.**
- Entra como `_superusers` (se salta las reglas).
- Se puede ejecutar varias veces sin duplicar: busca antes de crear.
- No borra ni modifica registros existentes.
- Usa `pb.filter()` para los filtros con valores.
- Crea los usuarios con contraseña aleatoria y `verified: true`. Esos usuarios no pueden entrar;
  solo entra quien exista en Rauthy con el mismo correo.
- Usa correos `@example.test` para los ficticios, y al menos dos usuarios para probar que uno no ve
  lo del otro.
- Fechas con formato `2026-12-31 10:00:00.000Z`. Relaciones: el `id` del registro.

## Ejemplo completo

Listas de tareas en las que cada persona ve solo lo suyo.

### `pb/colecciones.json`

```json
[
  {
    "id": "pbc_listas",
    "name": "listas",
    "type": "base",
    "listRule": "owner = @request.auth.id",
    "viewRule": "owner = @request.auth.id",
    "createRule": "@request.auth.id != \"\" && @request.body.owner = @request.auth.id",
    "updateRule": "owner = @request.auth.id && (@request.body.owner:isset = false || @request.body.owner = @request.auth.id)",
    "deleteRule": "owner = @request.auth.id",
    "fields": [
      {
        "id": "f_listas_owner",
        "name": "owner",
        "type": "relation",
        "collectionId": "_pb_users_auth_",
        "required": true,
        "maxSelect": 1,
        "cascadeDelete": true
      },
      {
        "id": "f_listas_nombre",
        "name": "nombre",
        "type": "text",
        "required": true,
        "max": 100
      },
      {
        "id": "f_listas_created",
        "name": "created",
        "type": "autodate",
        "onCreate": true,
        "onUpdate": false
      },
      {
        "id": "f_listas_updated",
        "name": "updated",
        "type": "autodate",
        "onCreate": true,
        "onUpdate": true
      }
    ],
    "indexes": [
      "CREATE UNIQUE INDEX idx_listas_owner_nombre ON listas (owner, nombre)"
    ]
  },
  {
    "id": "pbc_tareas",
    "name": "tareas",
    "type": "base",
    "listRule": "lista.owner = @request.auth.id",
    "viewRule": "lista.owner = @request.auth.id",
    "createRule": "@request.auth.id != \"\" && lista.owner = @request.auth.id",
    "updateRule": "lista.owner = @request.auth.id && @request.body.lista:isset = false",
    "deleteRule": "lista.owner = @request.auth.id",
    "fields": [
      {
        "id": "f_tareas_lista",
        "name": "lista",
        "type": "relation",
        "collectionId": "pbc_listas",
        "required": true,
        "maxSelect": 1,
        "cascadeDelete": true
      },
      {
        "id": "f_tareas_titulo",
        "name": "titulo",
        "type": "text",
        "required": true
      },
      {
        "id": "f_tareas_hecha",
        "name": "hecha",
        "type": "bool"
      },
      {
        "id": "f_tareas_prioridad",
        "name": "prioridad",
        "type": "select",
        "maxSelect": 1,
        "values": [
          "baja",
          "media",
          "alta"
        ]
      },
      {
        "id": "f_tareas_puntos",
        "name": "puntos",
        "type": "number",
        "onlyInt": true,
        "min": 0
      },
      {
        "id": "f_tareas_vence",
        "name": "vence",
        "type": "date"
      },
      {
        "id": "f_tareas_enlace",
        "name": "enlace",
        "type": "url"
      },
      {
        "id": "f_tareas_contacto",
        "name": "contacto",
        "type": "email"
      },
      {
        "id": "f_tareas_notas",
        "name": "notas",
        "type": "editor"
      },
      {
        "id": "f_tareas_extra",
        "name": "extra",
        "type": "json"
      },
      {
        "id": "f_tareas_adjunto",
        "name": "adjunto",
        "type": "file",
        "maxSelect": 1,
        "maxSize": 5242880,
        "mimeTypes": [
          "image/png",
          "image/jpeg",
          "application/pdf"
        ]
      },
      {
        "id": "f_tareas_created",
        "name": "created",
        "type": "autodate",
        "onCreate": true,
        "onUpdate": false
      }
    ],
    "indexes": [
      "CREATE INDEX idx_tareas_lista ON tareas (lista)"
    ]
  }
]
```

### `pb/datos.mjs`

```js
// Usuarios y datos de prueba. Se puede ejecutar varias veces sin duplicar nada.
import PocketBase from 'pocketbase';
import { randomBytes } from 'node:crypto';

const { PB_URL, PB_ADMIN_EMAIL, PB_ADMIN_PASSWORD } = process.env;
if (!PB_URL || !PB_ADMIN_EMAIL || !PB_ADMIN_PASSWORD) throw new Error('Faltan PB_URL, PB_ADMIN_EMAIL o PB_ADMIN_PASSWORD');
const OWNER = process.env.OWNER_EMAIL || 'ana@example.test';

const pb = new PocketBase(PB_URL);
pb.autoCancellation(false);
await pb.collection('_superusers').authWithPassword(PB_ADMIN_EMAIL, PB_ADMIN_PASSWORD);

// Devuelve el registro que cumple el filtro; si no existe, lo crea.
async function ensure(collection, filter, params, data) {
  try {
    return await pb.collection(collection).getFirstListItem(pb.filter(filter, params));
  } catch (e) {
    if (e.status !== 404) throw e;
    return pb.collection(collection).create(data);
  }
}

// La contraseña es aleatoria y no se usa: en LoboBase se entra con Rauthy.
async function user(email, name) {
  const password = randomBytes(24).toString('base64url');
  return ensure('users', 'email = {:email}', { email },
    { email, name, password, passwordConfirm: password, verified: true });
}

for (const [email, name] of [[OWNER, 'Ana'], ['luis@example.test', 'Luis']]) {
  const u = await user(email, name);
  const lista = await ensure('listas', 'owner = {:o} && nombre = {:n}', { o: u.id, n: 'Casa' }, { owner: u.id, nombre: 'Casa' });
  await ensure('tareas', 'lista = {:l} && titulo = {:t}', { l: lista.id, t: `Comprar pan (${name})` },
    { lista: lista.id, titulo: `Comprar pan (${name})`, prioridad: 'media', puntos: 1, vence: '2026-12-31 10:00:00.000Z' });
  console.log(`listo: ${email}`);
}
```
