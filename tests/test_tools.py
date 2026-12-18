"""Pruebas del cliente y del descubrimiento de volúmenes, sin servicios."""
import importlib.util
import json
import base64
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path
import unittest
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[1]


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


if __name__ == "__main__":
    unittest.main()
