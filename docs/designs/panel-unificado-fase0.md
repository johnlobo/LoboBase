# Panel unificado: resultado de la fase 0

Fecha: 2026-12-16. Plan: [panel-unificado-plan.md](panel-unificado-plan.md).
Fuente: código de Rauthy v0.38.3 en GitHub (`src/api`, `src/api_types`, `src/data`, `book/src/work/api_keys.md`).
**No se ha llamado a la API de Rauthy de producción ni se ha cambiado nada en el servidor.**

## Hallazgos

### 1. La API key del panel solo se puede ampliar a mano, en la administración de Rauthy

La documentación de Rauthy dice que, salvo el bootstrap inicial, **crear o modificar API keys solo se
hace desde la interfaz de administración**, y que una API key no puede gestionar otras API keys.
Además, el JSON de bootstrap no reconcilia: cambiarlo no actualiza una clave que ya existe.

Consecuencia: en producción el panel no puede ampliarse a sí mismo y `setup.py` no afecta a
instalaciones ya creadas. Hay que ampliar la clave `panel` a mano (procedimiento abajo). No hace falta
generar un secreto nuevo, así que `BOOTSTRAP_API_KEY_SECRET` no cambia.

### 2. Derechos mínimos necesarios

Grupos de acceso de Rauthy: `Users`, `Groups`, `Clients`, `Secrets`, etc. Derechos: `read`, `create`,
`update`, `delete`.

| Derecho | Para qué |
|---|---|
| `Users: read` | Listar usuarios, ver uno, listar los de un grupo |
| `Users: create` | Invitar (Magic Link) |
| `Users: update` | Asignar grupos, desactivar, reenviar |
| `Groups: read` | Listar grupos y comprobar que existen |

Sin `delete` de usuarios ni `create/update/delete` de grupos en la primera entrega. Las pestañas
Acceso y Usuarios no los necesitan. Crear grupos se puede añadir luego con `Groups: create`.

### 3. Rutas y comportamiento verificados en el código

| Operación | Ruta (bajo `/auth/v1`) | Derecho | Notas |
|---|---|---|---|
| Listar usuarios | `GET /users` | Users read | Con pocos usuarios devuelve `200` con todos. A partir del umbral `ssp_threshold` pagina con `206` y cabeceras `x-user-count`, `x-page-count`, `x-page-size` y un token de continuación. El panel debe soportar ambos casos |
| Un usuario | `GET /users/{id}` | Users read | |
| Usuario por email | `GET /users/email/{email}` | Users read | Útil para invitar sin duplicar |
| Crear usuario | `POST /users` | Users create | Cuerpo `NewUserRequest`: `email`, `language` y `roles` obligatorios; `groups`, nombres y `user_expires` opcionales. Sin contraseña, la cuenta se crea y Rauthy genera un Magic Link por correo |
| Actualizar usuario | `PUT /users/{id}` | Users update | **Reemplaza el usuario completo**: exige `email`, `roles`, `enabled` y `email_verified`. El panel debe leer, modificar y reescribir, como ya hace con los clientes OIDC |
| Listar grupos | `GET /groups` | Groups read | |
| Usuarios de un grupo | `GET /groups/{id}/users` | Users read | |

Detalles que condicionan el código:

- Los grupos de un usuario se cambian con el `PUT /users/{id}` completo. Un fallo de lectura previa o
  una carrera entre dos ediciones puede borrar roles o grupos. El panel debe leer y escribir de
  forma seguida y no tocar `roles`.
- Los nombres de grupo y de rol validan contra `^[a-z0-9-_/,:*]{2,64}$`. La validación del panel
  (`validate_group`) debe ser igual de estricta o más.
- Crear un usuario sin contraseña **depende de SMTP**: el Magic Link es el único mecanismo de alta.
  Según el comentario del propio código, si se enviara una contraseña en la petición, la cuenta se
  crea ya verificada y sin correo. Esta variante no se ha comprobado en la 0.38.3 con `NewUserRequest` y
  **no debe usarse**: el panel no fija contraseñas.

### 4. SMTP

`.env` define las seis variables `SMTP_*` con valor y `compose.yaml` pasa el fichero a Rauthy.
Esto no demuestra que el envío funcione. Hay que probarlo (abajo).

### 5. Entornos de ensayo

`local/setup.py` ya tenía `Users: read` y `Groups: read/create/delete`. Ahora tiene también
`Users: create/update`. `setup.py` (servidor) añade `Users: read/create/update` y `Groups: read`.
Solo afecta a despliegues nuevos.

## Procedimiento manual en producción (lo hace el administrador)

1. Entra en `https://id.vps1.digitalpartners.es/auth/v1/admin` con tu cuenta de administrador.
2. **API Keys** → clave `panel` → permisos.
3. Añade `Users: read, create, update` y `Groups: read`. Guarda.
4. No generes un secreto nuevo. Si lo haces, el panel dejará de poder entrar hasta que cambies
   `BOOTSTRAP_API_KEY_SECRET` en `.env` y recrees el panel.
5. Apunta en el registro de cambios que la clave `panel` ahora puede leer, crear y actualizar usuarios.

El panel no cambia en esta fase, así que ampliar la clave es inocuo hasta que se publique la fase 1.
Para deshacerlo, quita los derechos desde la misma pantalla.

## Pruebas de la fase 0 pendientes

Necesitan el servidor o un entorno `local/` con Docker y no se han hecho:

1. Con la clave ampliada, `GET /users` y `GET /groups` desde la red `lobobase` responden `200`.
2. Con la clave sin ampliar, responden `403` con un mensaje que nombra el derecho que falta.
   Sirve para que el panel muestre un aviso útil en lugar de un error genérico.
3. **Correo:** crear un usuario de prueba con `POST /users` a un email propio, comprobar que llega
   el Magic Link y borrar la cuenta desde la administración de Rauthy.
4. `PUT /users/{id}` con un usuario de prueba: añadirle un grupo y comprobar que `roles` y
   `email_verified` se conservan.

## Estado de salida de la fase 0

| Criterio | Estado |
|---|---|
| Rutas y cuerpos verificados | Hecho, contra el código de v0.38.3 |
| Derechos mínimos fijados | Hecho |
| `setup.py` y `local/setup.py` actualizados | Hecho |
| Clave de producción ampliada | Hecho (2026-12-16): `Users` read/create/update y `Groups` read |
| SMTP comprobado | Hecho: el correo de alta de un usuario de prueba llegó |
| Lectura de usuarios y grupos con la clave del panel | Hecho: `GET /users` y `GET /groups` devuelven 200 |
| `PUT /users/{id}` con la clave del panel | Pendiente: se comprobará en la fase 1 |
