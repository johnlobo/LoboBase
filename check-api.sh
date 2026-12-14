#!/usr/bin/env bash
# Comprueba que las APIs permiten lo que necesitará el panel. Requiere curl y jq.
# Uso: ./check-api.sh   (pide las credenciales; no las guarda)
set -euo pipefail
cd "$(dirname "$0")"
command -v jq >/dev/null || { echo "Instala jq"; exit 1; }
RA=http://127.0.0.1:8081/auth/v1
PB=http://127.0.0.1:8090/api
domain=$(grep '^AUTH_DOMAIN=' .env | cut -d= -f2)

read -rsp "Clave de API de Rauthy (nombre\$secreto): " key; echo
# La clave va por stdin para que no aparezca en la lista de procesos.
ra() { curl -sS --fail-with-body -K - -H "Host: $domain" -H "X-Forwarded-For: 127.0.0.1" -H "X-Forwarded-Proto: https" "$@" <<<"header = \"Authorization: API-Key $key\""; }

echo "Usuarios:  $(ra "$RA/users" | jq length)"
echo "Clientes:  $(ra "$RA/clients" | jq -r '[.[].id] | join(", ")')"
id=$(ra -H "Content-Type: application/json" -d '{"group":"panel-test"}' "$RA/groups" | jq -r .id)
echo "Grupo de prueba creado: $id"
ra -X DELETE "$RA/groups/$id" >/dev/null
echo "Grupo de prueba borrado"

read -rp "Email de superusuario de PocketBase: " email
read -rsp "Contraseña: " pass; echo
token=$(jq -n --arg i "$email" --arg p "$pass" '{identity:$i,password:$p}' |
  curl -sS --fail-with-body -H "Content-Type: application/json" -d @- "$PB/collections/_superusers/auth-with-password" | jq -r .token)
echo "Colecciones de PocketBase: $(curl -sS --fail-with-body -K - "$PB/collections" <<<"header = \"Authorization: $token\"" | jq -r '[.items[].name] | join(", ")')"
echo "OK: las dos APIs responden."
