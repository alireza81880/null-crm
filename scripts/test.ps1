# Runs the full test suite against a real PostgreSQL 16 database.
# Every integration test creates and drops its own throwaway database.
#
# Usage:
#   .\scripts\test.ps1
#   .\scripts\test.ps1 -DatabaseAdminUrl "postgres://postgres:postgres@127.0.0.1:5432/postgres"
param(
    [string]$DatabaseAdminUrl = "postgres://postgres@127.0.0.1:55432/postgres"
)

$ErrorActionPreference = "Continue"
$env:TEST_DATABASE_ADMIN_URL = $DatabaseAdminUrl

Write-Host "Using TEST_DATABASE_ADMIN_URL=$DatabaseAdminUrl"
cargo test -p null-crm-shared -p null-crm-server -p null-crm-ui -j 2
exit $LASTEXITCODE
