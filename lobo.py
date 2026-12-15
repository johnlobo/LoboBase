#!/usr/bin/env python3
"""Cliente mínimo de gestión. Solo usa la biblioteca estándar de Python."""
import argparse
import json
import os
import sys
import urllib.error
import urllib.parse
import urllib.request


class NoRedirect(urllib.request.HTTPRedirectHandler):
    """No reenviar una clave a otro destino mediante una redirección HTTP."""

    def redirect_request(self, req, fp, code, msg, headers, newurl):
        return None


def call(method, path, body=None):
    base, key = os.environ.get("LOBOBASE_URL", "").rstrip("/"), os.environ.get("LOBOBASE_KEY", "")
    url = urllib.parse.urlsplit(base)
    if not key or not url.hostname or url.username or url.password or url.query or url.fragment:
        raise ValueError("Configura LOBOBASE_URL (dominio del panel) y LOBOBASE_KEY")
    if url.scheme != "https" and not (url.scheme == "http" and url.hostname == "localhost"):
        raise ValueError("LOBOBASE_URL debe usar HTTPS o http://localhost")
    if len(key) != 64 or any(char not in "0123456789abcdef" for char in key):
        raise ValueError("LOBOBASE_KEY no tiene el formato esperado")
    req = urllib.request.Request(
        base + "/api/v1/" + path,
        data=json.dumps(body).encode() if body is not None else None,
        headers={"Authorization": "Bearer " + key, "Content-Type": "application/json", "Accept": "application/json"},
        method=method,
    )
    try:
        with urllib.request.build_opener(NoRedirect).open(req, timeout=180) as response:
            return json.load(response)
    except urllib.error.HTTPError as error:
        try:
            message = json.load(error).get("error", "Petición rechazada")
        except (ValueError, AttributeError):
            message = "Petición rechazada"
        raise ValueError(f"HTTP {error.code}: {message}") from None
    except urllib.error.URLError:
        raise ValueError("No se pudo conectar con LoboBase") from None


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    commands.add_parser("app", help="Ver la configuración de la app")
    export = commands.add_parser("exportar", help="Exportar el esquema")
    export.add_argument("archivo", nargs="?", help="Sin archivo, escribe en stdout")
    apply = commands.add_parser("aplicar", help="Fusionar un esquema JSON")
    apply.add_argument("archivo")
    redirects = commands.add_parser("retornos", help="Sustituir retornos del proyecto (cero o más)")
    redirects.add_argument("uri", nargs="*")
    group = commands.add_parser("grupo", help="Poner un prefijo de grupo existente, o quitarlo")
    group.add_argument("nombre", nargs="?", help="Sin nombre, elimina la restricción")
    args = parser.parse_args()
    try:
        if args.command == "app":
            result = call("GET", "app")
        elif args.command == "exportar":
            result = call("GET", "schema")
            if args.archivo:
                with open(args.archivo, "w", encoding="utf-8") as output:
                    json.dump(result, output, ensure_ascii=False, indent=2)
                    output.write("\n")
                return
        elif args.command == "aplicar":
            with open(args.archivo, encoding="utf-8") as source:
                result = call("PUT", "schema", json.load(source))
        elif args.command == "retornos":
            result = call("PUT", "redirect-uris", {"redirect_uris": args.uri})
        else:
            result = call("PUT", "group", {"group": args.nombre})
        print(json.dumps(result, ensure_ascii=False, indent=2))
    except (ValueError, OSError) as error:
        parser.exit(1, str(error) + "\n")


if __name__ == "__main__":
    main()
