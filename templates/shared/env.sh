#!/usr/bin/env bash
# Load trusted template-local settings without coupling unrelated commands.

source_template_env_file() {
  local env_file="$1"
  local allexport_was_enabled=false

  [ -f "${env_file}" ] || {
    echo "error: template environment is not a regular file: ${env_file}" >&2
    return 1
  }
  case "$-" in
    *a*) allexport_was_enabled=true ;;
  esac

  echo "==> loading template settings from ${env_file}"
  set -a
  # shellcheck disable=SC1090
  source "${env_file}"
  if [ "${allexport_was_enabled}" = true ]; then
    set -a
  else
    set +a
  fi
}

load_template_environment() {
  local template_dir="$1"
  local env_file="${template_dir}/.env"

  if [ -e "${env_file}" ] || [ -L "${env_file}" ]; then
    source_template_env_file "${env_file}"
  fi
}
