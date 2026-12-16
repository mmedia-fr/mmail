#!/usr/bin/env bash
# Reprise d'une commande qui télécharge (apt, curl, Gradle) : jusqu'à trois
# tentatives, avec une pause de 60 puis 120 s. Les dépôts de paquets refusent
# parfois les runners de GitHub pour un temps (Maven Central en 429, dépôt apt
# de Microsoft en 403) ; sans reprise, la CI d'une version s'arrêtait sur un
# refus passager. Usage : bash .github/reessayer.sh <commande> [arguments…]
set -u
n=1
until "$@"; do
  code=$?
  if [ "$n" -ge 3 ]; then
    echo "::error::échec après $n tentatives (code $code) : $*"
    exit "$code"
  fi
  pause=$((60 * n))
  echo "::warning::tentative $n en échec (code $code), nouvelle tentative dans $pause s : $*"
  sleep "$pause"
  n=$((n + 1))
done
