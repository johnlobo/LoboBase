#!/usr/bin/env python3
"""Copias de seguridad de LoboBase: Rauthy, estado del panel (claves de gestión), PocketBase y cada app.

  python copias.py crear                      copia todo (para los servicios unos segundos)
  python copias.py listar
  python copias.py restaurar <copia>          sustituye los datos actuales por los de la copia
  python copias.py restaurar <copia> --solo suite-app-tienda

Por defecto trabaja con la variante local; en el VPS: --entorno . --proyecto lobobase
Las copias contienen secretos y van sin cifrar.
"""
import argparse, datetime, hashlib, json, pathlib, shutil, subprocess, sys

ROOT = pathlib.Path(__file__).resolve().parent
HELPER = "alpine:3.22"


def docker(*args, **kw):
    r = subprocess.run(["docker", *args], capture_output="stdout" not in kw, **kw)
    if r.returncode:
        err = (r.stderr or b"").decode(errors="replace").strip()
        raise RuntimeError(f"docker {args[0]}: {err}")
    return (r.stdout or b"").decode(errors="replace").strip()


def containers(project):
    """Contenedores del proyecto compose y apps creadas por el panel."""
    ids = set(docker("ps", "-aq", "--filter", f"label=com.docker.compose.project={project}").split())
    # Las apps se reconocen por la red: así no se mezclan dos instalaciones en el mismo Docker.
    network = "lobobase" if project == "lobobase" else f"{project}_default"
    ids.update(docker("ps", "-aq", "--filter", "label=suite.app", "--filter", f"network={network}").split())
    return json.loads(docker("inspect", *sorted(ids))) if ids else []


def name_of(c):
    return c["Name"].lstrip("/")


def volumes_of(c):
    """Todos los volúmenes nombrados, incluido panel-data; no copiar el socket Docker."""
    return [m["Name"] for m in c["Mounts"] if m["Type"] == "volume"]


def sha256(path):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for block in iter(lambda: f.read(1 << 20), b""):
            h.update(block)
    return h.hexdigest()


def crear(args):
    found = containers(args.proyecto)
    targets = [(name_of(c), v) for c in found for v in volumes_of(c)]
    if not targets:
        sys.exit("No hay nada que copiar")
    dest = args.destino / datetime.datetime.now().strftime("%Y%m%d-%H%M%S")
    partial = dest.with_name(dest.name + ".incompleta")
    args.destino.mkdir(parents=True, exist_ok=True)
    args.destino.chmod(0o700)  # las copias llevan secretos
    partial.mkdir()

    running = [name_of(c) for c in found if c["State"]["Running"]]
    entries = []
    try:
        if running:
            docker("stop", *running)  # copia en frío: las bases de datos quedan coherentes
        for container, volume in targets:
            archive = partial / f"{volume}.tar.gz"
            with open(archive, "wb") as out:
                docker("run", "--rm", "-v", f"{volume}:/data:ro", HELPER,
                       "tar", "czf", "-", "-C", "/data", ".", stdout=out, stderr=subprocess.PIPE)
            entries.append({"container": container, "volume": volume,
                            "size": archive.stat().st_size, "sha256": sha256(archive)})
    finally:
        if running:
            docker("start", *running)

    apps = [{"container": name_of(c), "name": c["Config"]["Labels"]["suite.app"],
             "port": c["Config"]["Labels"]["suite.port"], "image": c["Config"]["Image"],
             "network": c["HostConfig"]["NetworkMode"],
             "publish": bool(c["HostConfig"]["PortBindings"])}
            for c in found if "suite.app" in (c["Config"]["Labels"] or {})]
    env = args.entorno / ".env"
    if env.exists():  # sin sus claves de cifrado, los datos de Rauthy no sirven
        shutil.copyfile(env, partial / "entorno.env")
    (partial / "manifiesto.json").write_text(
        json.dumps({"project": args.proyecto, "volumes": entries, "apps": apps}, indent=2))
    partial.rename(dest)
    print(f"Copia creada: {dest}")
    for e in entries:
        print(f"  {e['volume']:32} {e['size'] / 1024:10.1f} KB")
    if args.conservar:  # solo tras una copia correcta, y solo carpetas que sean copias completas
        complete = sorted(m.parent for m in args.destino.glob("????????-??????/manifiesto.json"))
        for old in complete[:-args.conservar]:
            shutil.rmtree(old)
            print(f"Borrada la antigua: {old.name}")


def listar(args):
    for d in sorted(args.destino.glob("*/manifiesto.json")):
        m = json.loads(d.read_text())
        print(d.parent.name, " ".join(e["container"] for e in m["volumes"]))


def restaurar(args):
    source = args.destino / args.copia
    manifest = json.loads((source / "manifiesto.json").read_text())
    entries = [e for e in manifest["volumes"] if not args.solo or e["container"] in args.solo]
    if not entries or (args.solo and len(entries) < len(args.solo)):
        sys.exit("La copia no contiene lo que pides; mira `listar`")

    # Todo se comprueba antes de tocar nada.
    for e in entries:
        if sha256(source / f"{e['volume']}.tar.gz") != e["sha256"]:
            sys.exit(f"Archivo dañado: {e['volume']}.tar.gz")
    env, saved = args.entorno / ".env", source / "entorno.env"
    if saved.exists() and env.exists() and env.read_bytes() != saved.read_bytes():
        sys.exit(f"{env} no es el de la copia. Apártalo para usar el de la copia.")

    print("Se SUSTITUIRÁN los datos de:", ", ".join(e["container"] for e in entries))
    if not args.si and input("Escribe «restaurar» para seguir: ") != "restaurar":
        sys.exit("No se ha cambiado nada")

    if saved.exists() and not env.exists():
        shutil.copyfile(saved, env)
    apps = {a["container"]: a for a in manifest["apps"]}
    if any(e["container"] not in apps for e in entries):
        subprocess.run(["docker", "compose", "up", "--no-start"], cwd=args.entorno, check=True)

    current = {name_of(c): c for c in containers(manifest["project"])}
    users = [n for n, c in current.items()
             if c["State"]["Running"] and set(volumes_of(c)) & {e["volume"] for e in entries}]
    if users:
        docker("stop", *users)
    for e in entries:
        with open(source / f"{e['volume']}.tar.gz", "rb") as data:
            docker("run", "--rm", "-i", "-v", f"{e['volume']}:/data", HELPER, "sh", "-c",
                   "find /data -mindepth 1 -delete && tar xzf - -C /data", stdin=data)
        app = apps.get(e["container"])
        if app and e["container"] not in current:  # la app se había borrado: se recrea
            ports = ["-p", f"127.0.0.1:{app['port']}:8090"] if app.get("publish", True) else []
            docker("create", "--name", app["container"], "--restart", "unless-stopped",
                   "--memory", "256m", "--pids-limit", "200",
                   "--network", app["network"], *ports,
                   "--label", f"suite.app={app['name']}", "--label", f"suite.port={app['port']}",
                   "-v", f"{e['volume']}:/pb/pb_data", app["image"])
    docker("start", *[e["container"] for e in entries])
    print("Restaurado.")
    if args.solo and any(e["container"] in apps for e in entries):
        print("Si la app se borró desde el panel, su cliente de login ya no está en Rauthy: "
              "restaura también el contenedor de Rauthy.")


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("--entorno", type=pathlib.Path, default=ROOT / "local", help="carpeta del compose")
    p.add_argument("--proyecto", default="suite-local", help="nombre del proyecto compose")
    p.add_argument("--destino", type=pathlib.Path, default=ROOT / "backups")
    sub = p.add_subparsers(dest="orden", required=True)
    c = sub.add_parser("crear")
    c.add_argument("--conservar", type=int, default=0, help="deja solo las N últimas copias")
    c.set_defaults(run=crear)
    sub.add_parser("listar").set_defaults(run=listar)
    r = sub.add_parser("restaurar")
    r.add_argument("copia")
    r.add_argument("--solo", action="append", help="nombre de contenedor (repetible)")
    r.add_argument("--si", action="store_true", help="no pedir confirmación")
    r.set_defaults(run=restaurar)
    args = p.parse_args()
    try:
        args.run(args)
    except RuntimeError as e:
        sys.exit(str(e))


if __name__ == "__main__":
    main()
