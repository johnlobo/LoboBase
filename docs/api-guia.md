# Guía práctica de la API de gestión

Cómo usar la API de LoboBase en el día a día. Esta guía explica el flujo de trabajo; el detalle de
cada ruta, validación y límite está en la [referencia](api.md).

Sustituye `PANEL` por la dirección de tu panel (por ejemplo, `panel.DOMINIO`) y `miapp` por el
nombre de tu app.

## Qué es

Una API pequeña, alojada en el propio panel (`https://PANEL/api/v1`), para que **un proyecto
configure su app** sin entrar en el panel ni en el administrador de PocketBase. Permite:

| Quiero… | Ruta | Orden de `lobo.py` |
|---|---|---|
| Ver mi app | `GET /app` | `app` |
| Ver mi esquema | `GET /schema` | `exportar` |
| Crear o cambiar colecciones y reglas | `PUT /schema` | `aplicar` |
| Dar de alta direcciones de retorno del login | `PUT /redirect-uris` | `retornos` |
| Limitar quién entra, por grupo | `PUT /group` | `grupo` |

Para **crear** apps hace falta otra clave, la de plataforma, y también se puede hacer por MCP:
[ver la referencia](api.md#crear-apps-clave-de-plataforma).

No sirve para borrar, parar o arrancar apps, ni para trabajar con los registros: eso sigue
siendo el panel y la API de PocketBase ([integración](integracion.md)).

**La clave equivale a administrar esa app.** Trátala como una contraseña de administrador: nunca en
el navegador, en git, en un chat ni en el código de una web.

## 1. Conseguir la clave

1. Entra en el panel (con tu passkey) y abre **Clave de gestión** dentro de la app.
2. Pulsa **Generar clave**. Se muestra **una sola vez**: cópiala.
3. Guárdala en tu gestor de contraseñas.

Solo hay una clave por app. Generar otra revoca la anterior, y *Revocar clave* la anula sin sustituirla.

## 2. Configurar tu equipo

Necesitas Python 3 y el fichero [`lobo.py`](../lobo.py) del repositorio (usa solo la biblioteca
estándar). Dos variables de entorno:

```powershell
$env:LOBOBASE_URL = "https://PANEL"
$env:LOBOBASE_KEY = Read-Host "Clave de gestión"
```

```sh
export LOBOBASE_URL=https://PANEL
read -rs LOBOBASE_KEY && export LOBOBASE_KEY
```

`LOBOBASE_URL` es solo la base, sin `/api/v1`. Las variables duran lo que la sesión de la terminal;
no las pongas en un fichero del proyecto.

Comprueba que funciona:

```sh
python lobo.py app
```

Debe devolver el nombre, la dirección, el cliente de login, los retornos y el grupo de tu app.

| Si ves… | Significa |
|---|---|
| `HTTP 401: Clave no válida` | La clave está mal copiada, revocada, o la app se recreó |
| `La clave no tiene el formato esperado` | No son 64 caracteres hexadecimales |
| `Configura LOBOBASE_URL…` | Falta una de las dos variables |
| `No se pudo conectar con LoboBase` | Dirección incorrecta o sin red |

## 3. Flujo de un proyecto nuevo

1. **Panel:** crea la app y guarda su contraseña de administrador.
2. **Panel:** genera la clave de gestión.
3. **Rauthy:** crea el grupo que podrá entrar (por ejemplo `miapp-users`) y añade a las personas.
   La API no crea grupos.
4. **Tu proyecto:** escribe el esquema en `pb/colecciones.json`. Puedes
   [pedírselo a una IA](datos-con-ia.md).
5. **Aplica el esquema y revisa los avisos:**

   ```sh
   python lobo.py aplicar pb/colecciones.json
   ```

6. **Limita el acceso:**

   ```sh
   python lobo.py grupo miapp-users
   ```

7. **Si tu web usa login por redirección o es móvil**, da de alta sus direcciones:

   ```sh
   python lobo.py retornos https://miapp.DOMINIO/entrar http://localhost:3000/entrar
   ```

8. Programa tu web siguiendo [nueva-app.md](nueva-app.md).

## 4. Trabajar con el esquema

El esquema es un fichero JSON en tu repositorio y la API lo **fusiona** con el que ya existe.

### Aplicar cambios

Edita `pb/colecciones.json` y vuelve a ejecutar `aplicar`. Repetirlo no cambia nada ni borra datos.
La respuesta es:

```json
{ "ok": true, "warnings": [] }
```

Cada `warnings` es un aviso por una regla vacía (`""`), que **deja esa operación abierta a todo
internet**. Corrígelo salvo que sea intencionado.

### Ver cómo está ahora

```sh
python lobo.py exportar actual.json
```

Compáralo con tu fichero para detectar cambios hechos a mano en `/_/`. La exportación omite
`users`, las colecciones `_*` y la configuración secreta de las colecciones de autenticación.

### Qué hace y qué no

| Quiero… | ¿Con la API? |
|---|---|
| Añadir una colección, un campo, un índice o una regla | Sí |
| Cambiar reglas o ajustes de un campo existente | Sí |
| Cambiar la regla de `users` o tocar sus campos | No: `users` está protegida |
| Borrar una colección o un campo | **No**: lo omitido se conserva. Hazlo en `/_/` |
| Cambiar el id o el tipo de un campo existente | No: perdería los datos |
| Renombrar un campo | Hazlo en `/_/`, o conserva su `id` y cambia solo el `name` |

### Reglas para escribir el esquema

- Cada colección y cada campo llevan un **`id` propio y estable** (`pbc_notas`, `f_notas_texto`).
  Si cambias un id, PocketBase lo trata como un campo nuevo y los datos del anterior no pasan.
- Las colecciones de tipo `view` llevan `viewQuery` y no necesitan `fields`.
- Una vista no puede leer tablas internas (las que empiezan por `_`, ni `sqlite_master`). El filtro
  es una lista de rechazo, no un sandbox.
- No incluyas `users` ni colecciones que empiecen por `_`.
- Las colecciones van **después** de aquellas a las que apuntan sus relaciones.

### Errores del esquema

Todos devuelven `400`. El mensaje indica qué ocurre:

| Mensaje | Qué hacer |
|---|---|
| Cada colección y campo necesita id, nombre y tipo | Falta un `id`, `name` o `type` |
| No se pueden modificar users ni las colecciones de sistema | Quita `users` o la colección `_…` |
| No se puede cambiar el id o tipo de un campo existente | Restaura el id original o crea un campo nuevo |
| Cada vista necesita un viewQuery de texto no vacío | Añade el `viewQuery` |
| Las vistas no pueden referenciar tablas internas… | Reescribe la consulta |
| PocketBase ha rechazado el esquema… | Revisa reglas, índices y relaciones |

La respuesta de PocketBase no se devuelve para no filtrar datos internos. Si no ves el motivo,
prueba el cambio con un esquema más pequeño, o impórtalo a mano en una app de pruebas para ver el
mensaje completo.

## 5. Login: retornos y grupo

**Retornos.** El login de Rauthy solo vuelve a direcciones registradas. Las de PocketBase ya están;
añade las de tu web si no usas la ventana emergente. La lista que envías **sustituye** a la
anterior de tu proyecto (las propias de PocketBase se conservan siempre). Solo HTTPS, o
`http://localhost`; sin comodines.

```sh
python lobo.py retornos https://miapp.DOMINIO/entrar    # deja solo esa
python lobo.py retornos                                 # vuelve a las propias de PocketBase
```

**Grupo.** Es un **prefijo**: `miapp-users` también admite `miapp-users-extra`.

```sh
python lobo.py grupo miapp-users    # solo entra quien tenga ese grupo
python lobo.py grupo                # quita la restricción: entra cualquier usuario de Rauthy
```

El grupo debe existir ya en Rauthy. Con `grupo` sin nombre, **cualquiera con cuenta en Rauthy podrá
entrar en tu app**.

## 6. Sin `lobo.py`: peticiones directas

Cabecera `Authorization: Bearer CLAVE`. Los errores tienen la forma `{"error": "mensaje"}`.

```sh
curl -H "Authorization: Bearer $LOBOBASE_KEY" "$LOBOBASE_URL/api/v1/app"

curl -X PUT -H "Authorization: Bearer $LOBOBASE_KEY" -H "Content-Type: application/json" \
     --data @pb/colecciones.json "$LOBOBASE_URL/api/v1/schema"

curl -X PUT -H "Authorization: Bearer $LOBOBASE_KEY" -H "Content-Type: application/json" \
     -d '{"group": "miapp-users"}' "$LOBOBASE_URL/api/v1/group"
```

```powershell
$h = @{ Authorization = "Bearer $env:LOBOBASE_KEY" }
Invoke-RestMethod -Uri "$env:LOBOBASE_URL/api/v1/app" -Headers $h
Invoke-RestMethod -Method Put -Uri "$env:LOBOBASE_URL/api/v1/schema" -Headers $h `
  -ContentType "application/json" -InFile pb/colecciones.json
```

`lobo.py` no sigue redirecciones HTTP, para no reenviar la clave a otro destino. Si usas otro
cliente, desactiva también las redirecciones.

## 7. Con una IA

Una IA puede ejecutar estas órdenes por ti, pero la clave no debe pasar por la conversación.

- Define `LOBOBASE_URL` y `LOBOBASE_KEY` en tu terminal antes de dejarla trabajar, y **no se la
  escribas en el chat**. Todo lo que ve la IA puede quedar registrado.
- Dale el esquema y el flujo de este documento, y la [referencia](api.md).
- Pídele que, antes de aplicar, te enseñe el diff del esquema y los avisos de reglas abiertas.
- Revisa tú las reglas de acceso: de ellas depende que los datos de cada usuario sean privados.
- Al terminar, **regenera la clave** si dudas de dónde ha podido quedar.

Texto que puedes darle:

> Gestiona la app con `python lobo.py` y las variables `LOBOBASE_URL` y `LOBOBASE_KEY`, que ya
> están en el entorno; no las muestres ni las escribas en ningún fichero. El esquema está en
> `pb/colecciones.json`; sigue `docs/api-guia.md`. Antes de `aplicar`, enséñame los cambios y no
> dejes reglas vacías sin que yo lo confirme. No uses `grupo` sin nombre.

## 8. Automatizarlo

Para aplicar el esquema desde la integración continua, guarda la clave como secreto del servicio y
ejecuta `python lobo.py aplicar pb/colecciones.json`. Es una opción para quien la necesite, y no está
probada en esta guía. Quien pueda ejecutar tu integración continua tiene en la práctica esa clave:
limita quién puede lanzarla y no la uses en ramas de desconocidos.

## 9. Mantenimiento de la clave

| Situación | Qué hacer |
|---|---|
| Se ha filtrado o la ha visto alguien | *Generar clave* en el panel: la anterior deja de valer |
| Una persona o herramienta ya no debe tener acceso | *Revocar clave*, o regenerarla |
| Borras la app y creas otra con el mismo nombre | La clave antigua no sirve: genera una nueva |
| Se recrea el contenedor de la app | Genera una clave nueva |
| Restauras una copia de seguridad del panel | Vuelven las claves de aquel momento: regenera las que importen |

## 10. Límites

Peticiones por minuto: 60 por clave, 600 en conjunto y 60 con claves desconocidas (se cuentan
aparte). Cuerpo máximo: 1 MiB. Pasados los límites, `429` y, en el cuerpo demasiado grande, `413`.
Cada operación de cambio deja una línea en los registros del panel con la app y el resultado, sin la
clave ni el contenido.

Tabla completa de códigos: [referencia](api.md#errores-y-límites).

## Lista de comprobación

- [ ] La clave está en un gestor de contraseñas y en una variable de entorno, no en git.
- [ ] El esquema está en git, con ids estables.
- [ ] Ningún aviso de reglas vacías que no sea intencionado.
- [ ] La app tiene un grupo asignado, si no es pública para todos tus usuarios.
- [ ] Has probado las reglas con dos usuarios distintos.
- [ ] Sabes cómo regenerar la clave si hace falta.
