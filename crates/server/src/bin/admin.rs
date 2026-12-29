//! Platform admin CLI (UC-01).
//!
//! Usage:
//!   admin migrate
//!   admin create-tenant --name <name> --slug <slug> --vertical clinic|real_estate|hotel|other
//!                        [--owner-name <name> --owner-phone 09... --owner-password <pw>]
//!                        [--api-key-name voice_agent]
//!   admin create-user --tenant <slug> --name <full name> --phone 09... --password <pw> --role owner|manager|staff|viewer
//!   admin issue-api-key --tenant <slug> [--name voice_agent]
//!   admin seed-demo

use null_crm_shared::dto::{Role, TenantSettings};

use null_crm_server::bootstrap::{
    create_tenant, create_user_with_password, find_tenant_by_slug, issue_api_key, seed_demo,
};
use null_crm_server::config::Config;
use null_crm_server::crypto::FieldCipher;
use null_crm_server::state::AppState;

const USAGE: &str = "Usage:
  admin migrate
  admin create-tenant --name <name> --slug <slug> [--vertical clinic|real_estate|hotel|other]
                       [--owner-name <name> --owner-phone 09... --owner-password <pw>]
                       [--api-key-name voice_agent]
  admin create-user --tenant <slug> --name <full name> --phone 09... --password <pw> --role owner|manager|staff|viewer
  admin issue-api-key --tenant <slug> [--name voice_agent]
  admin seed-demo
  admin drop-test-databases
  admin drop-database --name <db>";

fn flag(args: &[String], name: &str) -> Option<String> {
    let mut iter = args.iter();
    while let Some(item) = iter.next() {
        if item == name {
            return iter.next().cloned();
        }
    }
    None
}

fn require_flag(args: &[String], name: &str) -> Result<String, String> {
    flag(args, name).ok_or_else(|| format!("missing required flag {name}"))
}

#[tokio::main]
async fn main() {
    dotenvy::dotenv().ok();
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() || args[0] == "--help" || args[0] == "-h" {
        println!("{USAGE}");
        return;
    }
    if let Err(e) = run(&args).await {
        eprintln!("error: {e}");
        std::process::exit(1);
    }
}

async fn run(args: &[String]) -> Result<(), String> {
    let cmd = args[0].as_str();
    let cfg = Config::from_env()?;

    // Make sure the target database exists before connecting to it.
    {
        let opts: sqlx::postgres::PgConnectOptions = cfg
            .database_admin_url
            .parse()
            .map_err(|e| format!("invalid DATABASE_ADMIN_URL: {e}"))?;
        let db_name = opts.get_database().unwrap_or("postgres").to_string();
        let maint_pool = sqlx::PgPool::connect_with(opts.clone().database("postgres"))
            .await
            .map_err(|e| format!("connect maintenance database: {e}"))?;

        if cmd == "drop-test-databases" {
            let names: Vec<String> = sqlx::query_scalar(
                "SELECT datname FROM pg_database WHERE datname LIKE 'nullcrm_test_%'",
            )
            .fetch_all(&maint_pool)
            .await
            .map_err(|e| format!("list test databases: {e}"))?;
            for name in &names {
                sqlx::query(&format!("DROP DATABASE IF EXISTS \"{name}\" WITH (FORCE)"))
                    .execute(&maint_pool)
                    .await
                    .map_err(|e| format!("drop {name}: {e}"))?;
            }
            maint_pool.close().await;
            println!("dropped {} test databases", names.len());
            return Ok(());
        }
        if cmd == "drop-database" {
            let name = require_flag(args, "--name")?;
            if name.is_empty()
                || !name
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
            {
                return Err("نام دیتابیس نامعتبر است".to_string());
            }
            sqlx::query(&format!("DROP DATABASE IF EXISTS \"{name}\" WITH (FORCE)"))
                .execute(&maint_pool)
                .await
                .map_err(|e| format!("drop database: {e}"))?;
            maint_pool.close().await;
            println!("database dropped: {name}");
            return Ok(());
        }

        if null_crm_server::bootstrap::ensure_database(&maint_pool, &db_name).await? {
            println!("database created: {db_name}");
        }
        maint_pool.close().await;
    }

    let state = AppState::connect(cfg).await?;
    let cipher = FieldCipher::new(state.cfg.field_key);

    match cmd {
        "migrate" => {
            println!("migrations applied successfully");
            Ok(())
        }
        "create-tenant" => {
            let name = require_flag(args, "--name")?;
            let slug = require_flag(args, "--slug")?;
            let vertical = flag(args, "--vertical").unwrap_or_else(|| "clinic".to_string());
            let tenant = create_tenant(
                &state.admin_pool,
                &name,
                &slug,
                &vertical,
                &TenantSettings::default(),
            )
            .await?;
            println!("tenant created: slug={} id={}", tenant.slug, tenant.id);

            if let (Some(owner_name), Some(owner_phone), Some(owner_password)) = (
                flag(args, "--owner-name"),
                flag(args, "--owner-phone"),
                flag(args, "--owner-password"),
            ) {
                let user_id = create_user_with_password(
                    &state.admin_pool,
                    tenant.id,
                    &owner_name,
                    &owner_phone,
                    &owner_password,
                    Role::Owner,
                )
                .await?;
                println!("owner created: phone={} id={}", owner_phone, user_id);
            }
            if let Some(key_name) = flag(args, "--api-key-name") {
                let (id, prefix, raw) =
                    issue_api_key(&state.admin_pool, &cipher, tenant.id, &key_name).await?;
                println!("api key issued: id={id} prefix={prefix}");
                println!("API_KEY_SECRET (shown once): {raw}");
            }
            Ok(())
        }
        "create-user" => {
            let slug = require_flag(args, "--tenant")?;
            let tenant_id = find_tenant_by_slug(&state.admin_pool, &slug)
                .await?
                .ok_or_else(|| format!("tenant '{slug}' not found"))?;
            let name = require_flag(args, "--name")?;
            let phone = require_flag(args, "--phone")?;
            let password = require_flag(args, "--password")?;
            let role_raw = require_flag(args, "--role")?;
            let role = Role::parse(&role_raw).ok_or_else(|| "invalid --role".to_string())?;
            let id = create_user_with_password(
                &state.admin_pool,
                tenant_id,
                &name,
                &phone,
                &password,
                role,
            )
            .await?;
            println!("user created: phone={phone} role={role_raw} id={id}");
            Ok(())
        }
        "issue-api-key" => {
            let slug = require_flag(args, "--tenant")?;
            let tenant_id = find_tenant_by_slug(&state.admin_pool, &slug)
                .await?
                .ok_or_else(|| format!("tenant '{slug}' not found"))?;
            let name = flag(args, "--name").unwrap_or_else(|| "voice_agent".to_string());
            let (id, prefix, raw) =
                issue_api_key(&state.admin_pool, &cipher, tenant_id, &name).await?;
            println!("api key issued: id={id} prefix={prefix}");
            println!("API_KEY_SECRET (shown once): {raw}");
            Ok(())
        }
        "seed-demo" => {
            let summary = seed_demo(&state.admin_pool, &cipher, &state.cfg).await?;
            println!("demo seed complete");
            for (slug, id) in &summary.tenants {
                println!("  tenant: {slug} ({id})");
            }
            for (name, phone, role) in &summary.users {
                println!("  user: {name} | phone={phone} | role={role} | password=Demo@12345");
            }
            for (name, key) in &summary.api_keys {
                println!("  api key: {name} => {key}");
            }
            if summary.tenants.is_empty() && summary.api_keys.is_empty() {
                println!("  (demo tenants already existed; nothing changed)");
            }
            Ok(())
        }
        other => Err(format!("unknown command '{other}'\n{USAGE}")),
    }
}
