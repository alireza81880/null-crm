-- Null CRM v0.1 — initial schema (multi-tenant, RLS enabled + forced, tenant_id from app.tenant_id)
-- Run by the database owner/admin role. The application connects as `null_crm_app`
-- (NOSUPERUSER, NOBYPASSRLS) so every policy below is enforced for it.

CREATE EXTENSION IF NOT EXISTS btree_gist;

DO $$
BEGIN
  IF NOT EXISTS (SELECT FROM pg_roles WHERE rolname = 'null_crm_app') THEN
    CREATE ROLE null_crm_app LOGIN NOSUPERUSER NOBYPASSRLS;
  END IF;
END
$$;
ALTER ROLE null_crm_app LOGIN NOSUPERUSER NOBYPASSRLS;
GRANT USAGE ON SCHEMA public TO null_crm_app;

-- ---------------------------------------------------------------------------
-- Tenants (the tenant row itself is protected by RLS on `id = app.tenant_id`)
-- ---------------------------------------------------------------------------
CREATE TABLE tenants (
    id uuid PRIMARY KEY,
    name text NOT NULL,
    slug text NOT NULL UNIQUE,
    vertical text NOT NULL CHECK (vertical IN ('clinic', 'real_estate', 'hotel', 'other')),
    timezone text NOT NULL DEFAULT 'Asia/Tehran',
    settings jsonb NOT NULL DEFAULT '{"sms_sender": null, "reminder_hours_before": 24}'::jsonb,
    created_at timestamptz NOT NULL DEFAULT now()
);

-- ---------------------------------------------------------------------------
-- Users
-- ---------------------------------------------------------------------------
CREATE TABLE users (
    id uuid PRIMARY KEY,
    tenant_id uuid NOT NULL REFERENCES tenants (id) ON DELETE CASCADE,
    full_name text NOT NULL,
    phone text NOT NULL,
    password_hash text NOT NULL,
    role text NOT NULL CHECK (role IN ('owner', 'manager', 'staff', 'viewer')),
    active boolean NOT NULL DEFAULT true,
    failed_login_count integer NOT NULL DEFAULT 0,
    locked_until timestamptz,
    last_login_at timestamptz,
    created_at timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, phone)
);

CREATE TABLE refresh_tokens (
    id uuid PRIMARY KEY,
    tenant_id uuid NOT NULL REFERENCES tenants (id) ON DELETE CASCADE,
    user_id uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    family_id uuid NOT NULL,
    token_hash bytea NOT NULL UNIQUE,
    expires_at timestamptz NOT NULL,
    used_at timestamptz,
    revoked_at timestamptz,
    created_at timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX refresh_tokens_user_idx ON refresh_tokens (tenant_id, user_id);

CREATE TABLE api_keys (
    id uuid PRIMARY KEY,
    tenant_id uuid NOT NULL REFERENCES tenants (id) ON DELETE CASCADE,
    name text NOT NULL DEFAULT 'voice_agent',
    prefix text NOT NULL,
    key_hash bytea NOT NULL UNIQUE,
    secret_enc bytea NOT NULL,
    scopes text[] NOT NULL DEFAULT ARRAY['voice_agent'],
    revoked_at timestamptz,
    created_at timestamptz NOT NULL DEFAULT now()
);

-- ---------------------------------------------------------------------------
-- Leads
-- ---------------------------------------------------------------------------
CREATE TABLE leads (
    id uuid PRIMARY KEY,
    tenant_id uuid NOT NULL REFERENCES tenants (id) ON DELETE CASCADE,
    contact_name text,
    phone text NOT NULL,
    stage text NOT NULL DEFAULT 'new' CHECK (stage IN ('new', 'contacted', 'qualified', 'won', 'lost')),
    source text NOT NULL CHECK (source IN ('voice_call', 'manual', 'import')),
    tags text[] NOT NULL DEFAULT '{}',
    value_estimate bigint CHECK (value_estimate IS NULL OR value_estimate >= 0),
    owner_user_id uuid REFERENCES users (id) ON DELETE SET NULL,
    call_id uuid,
    appointment_id uuid,
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, phone)
);
CREATE INDEX leads_tenant_created_idx ON leads (tenant_id, created_at DESC, id DESC);
CREATE INDEX leads_tenant_stage_idx ON leads (tenant_id, stage);

CREATE TABLE lead_notes (
    id uuid PRIMARY KEY,
    tenant_id uuid NOT NULL REFERENCES tenants (id) ON DELETE CASCADE,
    lead_id uuid NOT NULL REFERENCES leads (id) ON DELETE CASCADE,
    author_user_id uuid NOT NULL REFERENCES users (id),
    body text NOT NULL CHECK (char_length(body) BETWEEN 1 AND 2000),
    created_at timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX lead_notes_lead_idx ON lead_notes (tenant_id, lead_id, created_at DESC);

-- ---------------------------------------------------------------------------
-- Catalog: services, resources, business hours
-- ---------------------------------------------------------------------------
CREATE TABLE services (
    id uuid PRIMARY KEY,
    tenant_id uuid NOT NULL REFERENCES tenants (id) ON DELETE CASCADE,
    name text NOT NULL,
    duration_min integer NOT NULL CHECK (duration_min IN (15, 20, 30, 45, 60)),
    buffer_min integer NOT NULL DEFAULT 0 CHECK (buffer_min BETWEEN 0 AND 30),
    active boolean NOT NULL DEFAULT true,
    created_at timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE resources (
    id uuid PRIMARY KEY,
    tenant_id uuid NOT NULL REFERENCES tenants (id) ON DELETE CASCADE,
    name text NOT NULL,
    kind text NOT NULL CHECK (kind IN ('person', 'room')),
    service_ids uuid[] NOT NULL DEFAULT '{}',
    created_at timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE business_hours (
    id uuid PRIMARY KEY,
    tenant_id uuid NOT NULL REFERENCES tenants (id) ON DELETE CASCADE,
    resource_id uuid NOT NULL REFERENCES resources (id) ON DELETE CASCADE,
    weekday smallint NOT NULL CHECK (weekday BETWEEN 0 AND 6),
    start_local time NOT NULL,
    end_local time NOT NULL,
    is_closed boolean NOT NULL DEFAULT false,
    CHECK (end_local > start_local)
);
CREATE INDEX business_hours_resource_idx ON business_hours (tenant_id, resource_id, weekday);

-- ---------------------------------------------------------------------------
-- Appointments: anti-overlap is guaranteed by the exclusion constraint
-- ---------------------------------------------------------------------------
CREATE TABLE appointments (
    id uuid PRIMARY KEY,
    tenant_id uuid NOT NULL REFERENCES tenants (id) ON DELETE CASCADE,
    service_id uuid NOT NULL REFERENCES services (id),
    resource_id uuid NOT NULL REFERENCES resources (id),
    customer_phone text NOT NULL,
    customer_first_name text,
    customer_last_name_enc bytea,
    national_id_enc bytea,
    national_id_last4 text CHECK (national_id_last4 IS NULL OR national_id_last4 ~ '^[0-9]{4}$'),
    slot tstzrange NOT NULL,
    status text NOT NULL CHECK (status IN ('pending_identity', 'confirmed', 'completed', 'cancelled', 'no_show')),
    source text NOT NULL CHECK (source IN ('staff', 'voice_agent')),
    notes text,
    version integer NOT NULL DEFAULT 1,
    identity_completed_at timestamptz,
    reminder_sent_at timestamptz,
    cancel_reason text,
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT no_overlap EXCLUDE USING gist (
        tenant_id WITH =,
        resource_id WITH =,
        slot WITH &&
    ) WHERE (status NOT IN ('cancelled'))
);
CREATE INDEX appointments_tenant_slot_idx ON appointments (tenant_id, lower(slot));
CREATE INDEX appointments_tenant_created_idx ON appointments (tenant_id, created_at DESC, id DESC);

CREATE TABLE calls (
    id uuid PRIMARY KEY,
    tenant_id uuid NOT NULL REFERENCES tenants (id) ON DELETE CASCADE,
    caller_phone text NOT NULL,
    started_at timestamptz NOT NULL,
    duration_sec integer CHECK (duration_sec IS NULL OR duration_sec >= 0),
    intent text,
    outcome text NOT NULL CHECK (outcome IN ('booked', 'lead_created', 'transferred', 'faq', 'missed', 'other')),
    summary text,
    agent_version text,
    lead_id uuid,
    appointment_id uuid,
    created_at timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX calls_tenant_created_idx ON calls (tenant_id, created_at DESC, id DESC);

ALTER TABLE leads
    ADD CONSTRAINT leads_call_fk FOREIGN KEY (call_id) REFERENCES calls (id) ON DELETE SET NULL;
ALTER TABLE leads
    ADD CONSTRAINT leads_appointment_fk FOREIGN KEY (appointment_id) REFERENCES appointments (id) ON DELETE SET NULL;
ALTER TABLE calls
    ADD CONSTRAINT calls_lead_fk FOREIGN KEY (lead_id) REFERENCES leads (id) ON DELETE SET NULL;
ALTER TABLE calls
    ADD CONSTRAINT calls_appointment_fk FOREIGN KEY (appointment_id) REFERENCES appointments (id) ON DELETE SET NULL;

CREATE TABLE identity_tokens (
    id uuid PRIMARY KEY,
    tenant_id uuid NOT NULL REFERENCES tenants (id) ON DELETE CASCADE,
    appointment_id uuid NOT NULL REFERENCES appointments (id) ON DELETE CASCADE,
    token_hash bytea NOT NULL UNIQUE,
    expires_at timestamptz NOT NULL,
    used_at timestamptz,
    failed_attempts integer NOT NULL DEFAULT 0,
    created_at timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX identity_tokens_appointment_idx ON identity_tokens (tenant_id, appointment_id, created_at DESC);

CREATE TABLE idempotency_keys (
    id uuid PRIMARY KEY,
    tenant_id uuid NOT NULL REFERENCES tenants (id) ON DELETE CASCADE,
    key text NOT NULL,
    endpoint text NOT NULL,
    request_hash bytea NOT NULL,
    response_status integer NOT NULL,
    response_body jsonb NOT NULL,
    expires_at timestamptz NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, key, endpoint)
);

CREATE TABLE audit_log (
    id uuid PRIMARY KEY,
    tenant_id uuid NOT NULL REFERENCES tenants (id) ON DELETE CASCADE,
    at timestamptz NOT NULL DEFAULT now(),
    actor_type text NOT NULL CHECK (actor_type IN ('user', 'service', 'system')),
    actor_id uuid,
    action text NOT NULL,
    entity text NOT NULL,
    entity_id uuid,
    diff jsonb
);
CREATE INDEX audit_log_tenant_at_idx ON audit_log (tenant_id, at DESC, id DESC);

CREATE TABLE webhooks (
    id uuid PRIMARY KEY,
    tenant_id uuid NOT NULL REFERENCES tenants (id) ON DELETE CASCADE,
    url text NOT NULL,
    events text[] NOT NULL,
    secret_enc bytea NOT NULL,
    active boolean NOT NULL DEFAULT true,
    created_at timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE jobs (
    id uuid PRIMARY KEY,
    tenant_id uuid NOT NULL REFERENCES tenants (id) ON DELETE CASCADE,
    kind text NOT NULL,
    payload jsonb NOT NULL DEFAULT '{}'::jsonb,
    run_at timestamptz NOT NULL DEFAULT now(),
    attempts integer NOT NULL DEFAULT 0,
    status text NOT NULL DEFAULT 'pending' CHECK (status IN ('pending', 'processing', 'done', 'failed')),
    last_error text,
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX jobs_due_idx ON jobs (status, run_at);

CREATE TABLE sms_outbox (
    id uuid PRIMARY KEY,
    tenant_id uuid NOT NULL REFERENCES tenants (id) ON DELETE CASCADE,
    phone text NOT NULL,
    body text NOT NULL,
    kind text NOT NULL DEFAULT 'identity_link',
    status text NOT NULL DEFAULT 'queued' CHECK (status IN ('queued', 'sent', 'failed')),
    created_at timestamptz NOT NULL DEFAULT now(),
    sent_at timestamptz
);
CREATE INDEX sms_outbox_tenant_idx ON sms_outbox (tenant_id, created_at DESC);

-- ---------------------------------------------------------------------------
-- Row Level Security: enabled and FORCED on every tenant-scoped table
-- ---------------------------------------------------------------------------
ALTER TABLE tenants ENABLE ROW LEVEL SECURITY;
ALTER TABLE tenants FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON tenants
    USING (id = nullif(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (id = nullif(current_setting('app.tenant_id', true), '')::uuid);

ALTER TABLE users ENABLE ROW LEVEL SECURITY;
ALTER TABLE users FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON users
    USING (tenant_id = nullif(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = nullif(current_setting('app.tenant_id', true), '')::uuid);

ALTER TABLE refresh_tokens ENABLE ROW LEVEL SECURITY;
ALTER TABLE refresh_tokens FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON refresh_tokens
    USING (tenant_id = nullif(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = nullif(current_setting('app.tenant_id', true), '')::uuid);

ALTER TABLE api_keys ENABLE ROW LEVEL SECURITY;
ALTER TABLE api_keys FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON api_keys
    USING (tenant_id = nullif(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = nullif(current_setting('app.tenant_id', true), '')::uuid);

ALTER TABLE leads ENABLE ROW LEVEL SECURITY;
ALTER TABLE leads FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON leads
    USING (tenant_id = nullif(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = nullif(current_setting('app.tenant_id', true), '')::uuid);

ALTER TABLE lead_notes ENABLE ROW LEVEL SECURITY;
ALTER TABLE lead_notes FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON lead_notes
    USING (tenant_id = nullif(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = nullif(current_setting('app.tenant_id', true), '')::uuid);

ALTER TABLE services ENABLE ROW LEVEL SECURITY;
ALTER TABLE services FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON services
    USING (tenant_id = nullif(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = nullif(current_setting('app.tenant_id', true), '')::uuid);

ALTER TABLE resources ENABLE ROW LEVEL SECURITY;
ALTER TABLE resources FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON resources
    USING (tenant_id = nullif(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = nullif(current_setting('app.tenant_id', true), '')::uuid);

ALTER TABLE business_hours ENABLE ROW LEVEL SECURITY;
ALTER TABLE business_hours FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON business_hours
    USING (tenant_id = nullif(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = nullif(current_setting('app.tenant_id', true), '')::uuid);

ALTER TABLE appointments ENABLE ROW LEVEL SECURITY;
ALTER TABLE appointments FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON appointments
    USING (tenant_id = nullif(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = nullif(current_setting('app.tenant_id', true), '')::uuid);

ALTER TABLE calls ENABLE ROW LEVEL SECURITY;
ALTER TABLE calls FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON calls
    USING (tenant_id = nullif(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = nullif(current_setting('app.tenant_id', true), '')::uuid);

ALTER TABLE identity_tokens ENABLE ROW LEVEL SECURITY;
ALTER TABLE identity_tokens FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON identity_tokens
    USING (tenant_id = nullif(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = nullif(current_setting('app.tenant_id', true), '')::uuid);

ALTER TABLE idempotency_keys ENABLE ROW LEVEL SECURITY;
ALTER TABLE idempotency_keys FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON idempotency_keys
    USING (tenant_id = nullif(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = nullif(current_setting('app.tenant_id', true), '')::uuid);

ALTER TABLE audit_log ENABLE ROW LEVEL SECURITY;
ALTER TABLE audit_log FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation_select ON audit_log FOR SELECT
    USING (tenant_id = nullif(current_setting('app.tenant_id', true), '')::uuid);
CREATE POLICY tenant_isolation_insert ON audit_log FOR INSERT
    WITH CHECK (tenant_id = nullif(current_setting('app.tenant_id', true), '')::uuid);

ALTER TABLE webhooks ENABLE ROW LEVEL SECURITY;
ALTER TABLE webhooks FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON webhooks
    USING (tenant_id = nullif(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = nullif(current_setting('app.tenant_id', true), '')::uuid);

ALTER TABLE jobs ENABLE ROW LEVEL SECURITY;
ALTER TABLE jobs FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON jobs
    USING (tenant_id = nullif(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = nullif(current_setting('app.tenant_id', true), '')::uuid);

ALTER TABLE sms_outbox ENABLE ROW LEVEL SECURITY;
ALTER TABLE sms_outbox FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON sms_outbox
    USING (tenant_id = nullif(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = nullif(current_setting('app.tenant_id', true), '')::uuid);

-- ---------------------------------------------------------------------------
-- Privileges for the application role
-- ---------------------------------------------------------------------------
GRANT SELECT, INSERT, UPDATE, DELETE ON ALL TABLES IN SCHEMA public TO null_crm_app;
-- audit_log is append-only: the app role can never update or delete rows.
REVOKE UPDATE, DELETE, TRUNCATE ON audit_log FROM null_crm_app;
ALTER DEFAULT PRIVILEGES IN SCHEMA public GRANT SELECT, INSERT, UPDATE, DELETE ON TABLES TO null_crm_app;

-- ---------------------------------------------------------------------------
-- Narrow SECURITY DEFINER lookups used before a tenant context exists
-- (login by phone, refresh token, API key, public identity token).
-- Each returns only the minimal columns needed; EXECUTE is granted to the app role only.
-- ---------------------------------------------------------------------------
CREATE FUNCTION auth_find_users(p_phone text)
RETURNS TABLE (
    user_id uuid,
    tenant_id uuid,
    full_name text,
    user_role text,
    user_active boolean,
    password_hash text,
    locked_until timestamptz,
    failed_login_count integer
)
LANGUAGE sql
SECURITY DEFINER
SET search_path = public, pg_catalog
AS $$
    SELECT u.id, u.tenant_id, u.full_name, u.role, u.active, u.password_hash, u.locked_until, u.failed_login_count
    FROM users u
    WHERE u.phone = p_phone
    ORDER BY u.created_at, u.id;
$$;

CREATE FUNCTION auth_service_key_lookup(p_key_hash bytea)
RETURNS TABLE (
    key_id uuid,
    tenant_id uuid,
    key_prefix text,
    secret_enc bytea,
    key_scopes text[],
    revoked_at timestamptz
)
LANGUAGE sql
SECURITY DEFINER
SET search_path = public, pg_catalog
AS $$
    SELECT k.id, k.tenant_id, k.prefix, k.secret_enc, k.scopes, k.revoked_at
    FROM api_keys k
    WHERE k.key_hash = p_key_hash;
$$;

CREATE FUNCTION auth_refresh_lookup(p_token_hash bytea)
RETURNS TABLE (
    token_id uuid,
    tenant_id uuid,
    user_id uuid,
    family_id uuid,
    expires_at timestamptz,
    used_at timestamptz,
    revoked_at timestamptz
)
LANGUAGE sql
SECURITY DEFINER
SET search_path = public, pg_catalog
AS $$
    SELECT r.id, r.tenant_id, r.user_id, r.family_id, r.expires_at, r.used_at, r.revoked_at
    FROM refresh_tokens r
    WHERE r.token_hash = p_token_hash;
$$;

CREATE FUNCTION public_identity_lookup(p_token_hash bytea)
RETURNS TABLE (
    token_id uuid,
    tenant_id uuid,
    appointment_id uuid,
    expires_at timestamptz,
    used_at timestamptz,
    failed_attempts integer
)
LANGUAGE sql
SECURITY DEFINER
SET search_path = public, pg_catalog
AS $$
    SELECT t.id, t.tenant_id, t.appointment_id, t.expires_at, t.used_at, t.failed_attempts
    FROM identity_tokens t
    WHERE t.token_hash = p_token_hash;
$$;

REVOKE ALL ON FUNCTION auth_find_users(text) FROM PUBLIC;
REVOKE ALL ON FUNCTION auth_service_key_lookup(bytea) FROM PUBLIC;
REVOKE ALL ON FUNCTION auth_refresh_lookup(bytea) FROM PUBLIC;
REVOKE ALL ON FUNCTION public_identity_lookup(bytea) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION auth_find_users(text) TO null_crm_app;
GRANT EXECUTE ON FUNCTION auth_service_key_lookup(bytea) TO null_crm_app;
GRANT EXECUTE ON FUNCTION auth_refresh_lookup(bytea) TO null_crm_app;
GRANT EXECUTE ON FUNCTION public_identity_lookup(bytea) TO null_crm_app;
