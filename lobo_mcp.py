#!/usr/bin/env python3
"""Servidor MCP de LoboBase (stdio): crear y configurar apps desde una IA.

Solo usa la biblioteca estándar. Las claves se guardan en ficheros privados y nunca se devuelven
en la conversación:

    ~/.config/lobobase/plataforma.env    LOBOBASE_URL y LOBOBASE_PLATFORM_KEY (lo creas tú)
    ~/.config/lobobase/apps/<app>.env    claves de cada app (lo escribe crear_app)
"""
import json
import os
from pathlib import Path
import re
import sys

import lobo

PROTOCOLS = ["2025-06-18", "2025-03-26", "2024-11-05"]
NAME = re.compile(r"[a-z][a-z0-9-]{1,29}")
APP = {"type": "string", "description": "Nombre de la app", "pattern": "^[a-z][a-z0-9-]{1,29}$"}


def home():
    return Path(os.environ.get("LOBOBASE_CONFIG_DIR") or Path.home() / ".config" / "lobobase")


def read_env(path):
    try:
        lines = path.read_text(encoding="utf-8").splitlines()
    except FileNotFoundError:
        return {}
    return dict(line.split("=", 1) for line in lines if "=" in line and not line.startswith("#"))


def platform():
    saved = read_env(home() / "plataforma.env")
    base = os.environ.get("LOBOBASE_URL") or saved.get("LOBOBASE_URL", "")
    key = os.environ.get("LOBOBASE_PLATFORM_KEY") or saved.get("LOBOBASE_PLATFORM_KEY", "")
    if not base or not key:
        raise ValueError(f"Falta la clave de plataforma: genérala en el panel y guarda LOBOBASE_URL y "
                         f"LOBOBASE_PLATFORM_KEY en {home() / 'plataforma.env'} (permisos 600)")
    return base, key


def app_file(name):
    # El nombre acaba en una ruta: se valida siempre, venga de donde venga.
    if not isinstance(name, str) or not NAME.fullmatch(name):
        raise ValueError("Nombre de app no válido: de 2 a 30 minúsculas, números o guiones, empezando por letra")
    return home() / "apps" / (name + ".env")


def app_call(name, method, path, body=None):
    saved = read_env(app_file(name))
    if not saved.get("LOBOBASE_KEY"):
        raise ValueError(f"No hay clave de gestión de «{name}» en {app_file(name)}. Si la app no la creó este "
                         "servidor, genera la clave en el panel y guárdala ahí con LOBOBASE_URL y LOBOBASE_KEY")
    return lobo.call(method, path, body, base=saved.get("LOBOBASE_URL", ""), key=saved["LOBOBASE_KEY"])


def list_apps():
    base, key = platform()
    return lobo.call("GET", "apps", base=base, key=key)


def create_app(nombre, miembros=()):
    path = app_file(nombre)
    base, key = platform()
    path.parent.mkdir(mode=0o700, parents=True, exist_ok=True)
    # Se reserva el fichero antes de crear la app: si no se puede escribir, no se pierde la clave.
    try:
        handle = os.open(path, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
    except FileExistsError:
        raise ValueError(f"Ya existe {path}: no se sobrescriben claves. Si es de una app borrada, retíralo antes") from None
    with os.fdopen(handle, "w", encoding="utf-8") as output:
        try:
            result = lobo.call("POST", "apps", {"name": nombre, "members": list(miembros)}, base=base, key=key)
        except BaseException:
            path.unlink()
            raise
        output.write(f"LOBOBASE_URL={base}\nLOBOBASE_KEY={result.pop('key') or ''}\nPB_URL={result['url']}\n"
                     f"PB_ADMIN_EMAIL={result.pop('admin_email')}\nPB_ADMIN_PASSWORD={result.pop('admin_password')}\n")
    return {**result, "claves_guardadas_en": str(path)}


def redirects(app, retornos):
    return app_call(app, "PUT", "redirect-uris", {"redirect_uris": retornos})


def tool(name, description, properties, required, run, **hints):
    return name, {"name": name, "description": description, "annotations": hints, "inputSchema": {
        "type": "object", "properties": properties, "required": required, "additionalProperties": False}}, run


TOOLS = {name: (spec, run) for name, spec, run in [
    tool("listar_apps", "Lista las aplicaciones de LoboBase con su dirección y si están en marcha.", {}, [],
         list_apps, readOnlyHint=True),
    tool("crear_app", "Crea una aplicación: PocketBase propio, login con Rauthy y un grupo exigido para entrar. Guarda las "
         "claves en un fichero privado y devuelve su ruta, no su contenido. Sin miembros, nadie puede entrar todavía.",
         {"nombre": APP, "miembros": {"type": "array", "maxItems": 20, "items": {"type": "string"},
                                      "description": "Correos que podrán entrar. Deben tener ya cuenta en LoboBase."}},
         ["nombre"], create_app, destructiveHint=False),
    tool("ver_app", "Muestra dirección, cliente de login, retornos y grupo de una app.", {"app": APP}, ["app"],
         lambda app: app_call(app, "GET", "app"), readOnlyHint=True),
    tool("exportar_esquema", "Devuelve las colecciones y reglas de una app, sin registros.", {"app": APP}, ["app"],
         lambda app: app_call(app, "GET", "schema"), readOnlyHint=True),
    tool("aplicar_esquema", "Fusiona colecciones de PocketBase en una app; lo omitido se conserva. Cada colección y campo "
         "necesita id, name y type. Una regla vacía (\"\") deja esos datos abiertos a internet; null los bloquea.",
         {"app": APP, "colecciones": {"type": "array", "minItems": 1, "items": {"type": "object"}}}, ["app", "colecciones"],
         lambda app, colecciones: app_call(app, "PUT", "schema", colecciones), destructiveHint=True, idempotentHint=True),
    tool("poner_retornos", "SUSTITUYE las direcciones de retorno del login de una app (consulta antes ver_app). Las del "
         "propio PocketBase se conservan. Solo HTTPS o http://localhost.",
         {"app": APP, "retornos": {"type": "array", "maxItems": 32, "items": {"type": "string"}}}, ["app", "retornos"],
         redirects, destructiveHint=True, idempotentHint=True),
]}


def call_tool(params):
    spec, run = TOOLS[params["name"]]
    args = params.get("arguments") or {}
    schema = spec["inputSchema"]
    try:
        if not isinstance(args, dict) or set(args) - set(schema["properties"]) or set(schema["required"]) - set(args):
            raise ValueError("Parámetros no válidos para " + spec["name"])
        for key, value in args.items():
            if not isinstance(value, list if schema["properties"][key]["type"] == "array" else str):
                raise ValueError("Parámetros no válidos para " + spec["name"])
        text, failed = json.dumps(run(**args), ensure_ascii=False, indent=2), False
    except (ValueError, OSError) as error:
        text, failed = str(error), True
    return {"content": [{"type": "text", "text": text}], "isError": failed}


def handle(message):
    """Respuesta JSON-RPC, o None si es una notificación."""
    if not isinstance(message, dict) or not isinstance(message.get("method"), str):
        return {"jsonrpc": "2.0", "id": None, "error": {"code": -32600, "message": "Petición no válida"}}
    if "id" not in message:
        return None
    method, params = message["method"], message.get("params") or {}
    answer = {"jsonrpc": "2.0", "id": message["id"]}
    if method == "initialize":
        asked = params.get("protocolVersion")
        answer["result"] = {"protocolVersion": asked if asked in PROTOCOLS else PROTOCOLS[0],
                            "capabilities": {"tools": {}}, "serverInfo": {"name": "lobobase", "version": "1.0.0"}}
    elif method == "ping":
        answer["result"] = {}
    elif method == "tools/list":
        answer["result"] = {"tools": [spec for spec, _ in TOOLS.values()]}
    elif method == "tools/call" and params.get("name") in TOOLS:
        answer["result"] = call_tool(params)
    elif method == "tools/call":
        answer["error"] = {"code": -32602, "message": "Herramienta desconocida"}
    else:
        answer["error"] = {"code": -32601, "message": "Método no disponible"}
    return answer


def main():
    for line in sys.stdin:
        if not line.strip():
            continue
        try:
            answer = handle(json.loads(line))
        except ValueError:
            answer = {"jsonrpc": "2.0", "id": None, "error": {"code": -32700, "message": "JSON no válido"}}
        if answer is not None:
            print(json.dumps(answer, ensure_ascii=False), flush=True)


if __name__ == "__main__":
    main()
