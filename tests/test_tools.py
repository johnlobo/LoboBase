"""Pruebas del cliente y del descubrimiento de volúmenes, sin servicios."""
import importlib.util
import json
import base64
import os
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path
import unittest
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT))  # lobo_mcp importa lobo


def load(name):
    spec = importlib.util.spec_from_file_location(name, ROOT / (name + ".py"))
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


class Tools(unittest.TestCase):
    def test_setup_genera_permisos_para_grupos_automaticos(self):
        with tempfile.TemporaryDirectory() as directory:
            script = Path(directory) / "setup.py"
            shutil.copyfile(ROOT / "setup.py", script)
            result = subprocess.run([sys.executable, str(script), "example.test", "admin@example.test"], capture_output=True)
            self.assertEqual(result.returncode, 0)
            env = dict(line.split("=", 1) for line in (Path(directory) / ".env").read_text().splitlines())
            config = json.loads(base64.b64decode(env["BOOTSTRAP_API_KEY"]))
            group = next(right for right in config["access"] if right["group"] == "Groups")
            self.assertEqual(set(group["access_rights"]), {"read", "create", "delete"})

    def test_backup_incluye_volumen_del_panel(self):
        copias = load("copias")
        container = {"Id": "panel", "Name": "/suite-local-panel-1", "State": {"Running": False},
                     "Config": {"Labels": {}}, "Mounts": [{"Type": "bind", "Source": "/var/run/docker.sock"},
                                                          {"Type": "volume", "Name": "suite-local_panel-data"}]}
        self.assertEqual(copias.volumes_of(container), ["suite-local_panel-data"])
        with patch.object(copias, "docker", side_effect=["panel", "", json.dumps([container])]):
            self.assertEqual(copias.containers("suite-local"), [container])
        for path in ["compose.yaml", "local/compose.yaml"]:
            self.assertIn("- panel-data:/data", (ROOT / path).read_text())

    def test_cliente_no_expone_clave_malformada(self):
        lobo = load("lobo")
        key = "valor-privado\n"
        with patch.dict("os.environ", {"LOBOBASE_URL": "https://example.test", "LOBOBASE_KEY": key}):
            with self.assertRaises(ValueError) as error:
                lobo.call("GET", "app")
        self.assertNotIn("valor-privado", str(error.exception))

    def test_cliente_rechaza_destinos_inseguros(self):
        lobo = load("lobo")
        for url in ["http://example.test", "https://usuario@example.test", "https://example.test?x=y"]:
            with patch.dict("os.environ", {"LOBOBASE_URL": url, "LOBOBASE_KEY": "prueba"}):
                with self.assertRaises(ValueError):
                    lobo.call("GET", "app")
        self.assertIsNone(lobo.NoRedirect().redirect_request(None, None, 302, "", {}, "https://example.test"))


class Mcp(unittest.TestCase):
    CREATED = {"name": "demo", "url": "https://demo.example.test", "group": "demo-users", "oidc_client": "app-demo",
               "key": "a" * 64, "admin_email": "admin@example.test", "admin_password": "secreta", "warnings": []}

    def setUp(self):
        self.mcp = load("lobo_mcp")
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.home = Path(directory.name)
        env = patch.dict("os.environ", {"LOBOBASE_CONFIG_DIR": directory.name, "LOBOBASE_URL": "https://panel.example.test",
                                        "LOBOBASE_PLATFORM_KEY": "b" * 64})
        env.start()
        self.addCleanup(env.stop)

    def use(self, name, **arguments):
        answer = self.mcp.handle({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": name, "arguments": arguments}})
        return answer["result"]["isError"], answer["result"]["content"][0]["text"]

    def test_crear_guarda_las_claves_y_no_las_devuelve(self):
        with patch.object(self.mcp.lobo, "call", return_value=dict(self.CREATED)) as call:
            failed, text = self.use("crear_app", nombre="demo", miembros=["ana@example.test"])
        self.assertFalse(failed)
        self.assertEqual(call.call_args.args[2], {"name": "demo", "members": ["ana@example.test"]})
        self.assertNotIn("a" * 64, text)
        self.assertNotIn("secreta", text)
        path = self.home / "apps" / "demo.env"
        self.assertEqual(path.stat().st_mode & 0o777, 0o600)
        self.assertEqual(self.mcp.read_env(path)["LOBOBASE_KEY"], "a" * 64)
        # Repetir no pisa las claves ni llega a llamar a la API.
        with patch.object(self.mcp.lobo, "call") as call:
            self.assertTrue(self.use("crear_app", nombre="demo")[0])
        call.assert_not_called()
        # Las demás herramientas usan la clave de la app, no la de plataforma.
        with patch.object(self.mcp.lobo, "call", return_value={}) as call:
            self.assertFalse(self.use("ver_app", app="demo")[0])
        self.assertEqual(call.call_args.kwargs["key"], "a" * 64)

    def test_un_fallo_al_crear_no_deja_fichero(self):
        with patch.object(self.mcp.lobo, "call", side_effect=ValueError("HTTP 409: Ya existe")):
            self.assertEqual(self.use("crear_app", nombre="demo"), (True, "HTTP 409: Ya existe"))
        self.assertFalse((self.home / "apps" / "demo.env").exists())

    def test_rechaza_rutas_y_parametros_raros(self):
        with patch.object(self.mcp.lobo, "call") as call:
            for name in ["../fuera", "/etc/x", "A", "demo\n", ""]:
                self.assertTrue(self.use("crear_app", nombre=name)[0])
                self.assertTrue(self.use("ver_app", app=name)[0])
            self.assertTrue(self.use("crear_app")[0])
            self.assertTrue(self.use("crear_app", nombre="demo", otro=1)[0])
            self.assertTrue(self.use("crear_app", nombre="demo", miembros="ana@example.test")[0])
        call.assert_not_called()

    def test_protocolo_por_stdio(self):
        messages = [{"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2025-03-26"}},
                    {"jsonrpc": "2.0", "method": "notifications/initialized"},
                    {"jsonrpc": "2.0", "id": 2, "method": "tools/list"}, {"jsonrpc": "2.0", "id": 3, "method": "nada"}]
        text = "\n".join(map(json.dumps, messages)) + "\nno es json\n"
        result = subprocess.run([sys.executable, str(ROOT / "lobo_mcp.py")], input=text, capture_output=True, text=True, env=dict(os.environ))
        answers = [json.loads(line) for line in result.stdout.splitlines()]
        self.assertEqual([a["id"] for a in answers], [1, 2, 3, None])
        self.assertEqual(answers[0]["result"]["protocolVersion"], "2025-03-26")
        self.assertEqual(len(answers[1]["result"]["tools"]), 6)
        self.assertEqual([a["error"]["code"] for a in answers[2:]], [-32601, -32700])


if __name__ == "__main__":
    unittest.main()
