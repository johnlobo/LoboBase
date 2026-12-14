#!/usr/bin/env bash
# Genera .env con dominios y secretos. Uso: ./setup.sh auth.midominio.com data.midominio.com yo@midominio.com
set -euo pipefail
cd "$(dirname "$0")"
[ $# -eq 3 ] || { echo "Uso: $0 <dominio-auth> <dominio-datos> <email-admin>"; exit 1; }
[ -e .env ] && { echo ".env ya existe; no lo sobrescribo (perderías las claves de cifrado)."; exit 1; }
umask 077
key_id=$(openssl rand -hex 4)
cat > .env <<ENV
AUTH_DOMAIN=$1
DATA_DOMAIN=$2
PUB_URL=$1
RP_ID=$1
RP_ORIGIN=https://$1:443
BOOTSTRAP_ADMIN_EMAIL=$3
HQL_SECRET_RAFT=$(openssl rand -hex 24)
HQL_SECRET_API=$(openssl rand -hex 24)
ENC_KEYS=$key_id/$(openssl rand -base64 32)
ENC_KEY_ACTIVE=$key_id

# Correo (necesario para invitar usuarios y recuperar contraseñas). Descomenta y rellena:
#SMTP_URL=
#SMTP_USERNAME=
#SMTP_PASSWORD=
#SMTP_FROM=Rauthy <no-reply@midominio.com>
ENV
echo "Creado .env"
