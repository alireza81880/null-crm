#!/bin/bash
# Creates the non-superuser application role used for all tenant traffic.
# Runs once, on the first start of the postgres container (docker-entrypoint-initdb.d).
# The application role is NOSUPERUSER + NOBYPASSRLS so every RLS policy applies to it.
set -e
APP_PASSWORD="${APP_DB_PASSWORD:-null_crm_app_dev}"

psql -v ON_ERROR_STOP=1 --username "$POSTGRES_USER" --dbname "$POSTGRES_DB" <<-EOSQL
DO \$\$
BEGIN
  IF NOT EXISTS (SELECT FROM pg_roles WHERE rolname = 'null_crm_app') THEN
    CREATE ROLE null_crm_app LOGIN PASSWORD '${APP_PASSWORD}' NOSUPERUSER NOBYPASSRLS;
  END IF;
END
\$\$;
ALTER ROLE null_crm_app WITH LOGIN NOSUPERUSER NOBYPASSRLS PASSWORD '${APP_PASSWORD}';
GRANT CONNECT ON DATABASE "${POSTGRES_DB}" TO null_crm_app;
EOSQL
