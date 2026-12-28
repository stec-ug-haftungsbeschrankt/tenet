// @generated automatically by Diesel CLI.

diesel::table! {
    applications (id) {
        id -> Uuid,
        application_type -> Text,
        storage_id -> Nullable<Uuid>,
        created_at -> Timestamp,
        updated_at -> Nullable<Timestamp>,
        db_tenant_id -> Uuid,
    }
}

diesel::table! {
    roles (id) {
        id -> Uuid,
        role_type -> Text,
        user_id -> Uuid,
        application_id -> Uuid,
        created_at -> Timestamp,
        updated_at -> Nullable<Timestamp>,
        db_tenant_id -> Uuid,
    }
}

diesel::table! {
    storages (id) {
        id -> Uuid,
        storage_type -> Text,
        path -> Nullable<Text>,
        connection_string -> Nullable<Text>,
        schema -> Nullable<Text>,
        table_prefix -> Nullable<Text>,
        created_at -> Timestamp,
        updated_at -> Nullable<Timestamp>,
        db_tenant_id -> Uuid,
    }
}

diesel::table! {
    tenants (id) {
        id -> Uuid,
        title -> Text,
        created_at -> Timestamp,
        updated_at -> Nullable<Timestamp>,
    }
}

diesel::table! {
    users (id) {
        id -> Uuid,
        email -> Text,
        email_verified -> Bool,
        password -> Text,
        encryption_mode -> Text,
        full_name -> Text,
        created_at -> Timestamp,
        updated_at -> Nullable<Timestamp>,
        db_tenant_id -> Uuid,
        disabled -> Bool,
        failed_logins -> Int4,
        locked_until -> Nullable<Timestamp>,
    }
}

diesel::table! {
    user_tokens (id) {
        id -> Uuid,
        purpose -> Text,
        token_hash -> Bytea,
        created_at -> Timestamp,
        expires_at -> Timestamp,
        user_id -> Uuid,
        db_tenant_id -> Uuid,
    }
}

diesel::table! {
    sessions (id) {
        id -> Uuid,
        token_hash -> Bytea,
        created_at -> Timestamp,
        expires_at -> Timestamp,
        user_id -> Uuid,
        db_tenant_id -> Uuid,
    }
}

diesel::table! {
    totp (user_id) {
        user_id -> Uuid,
        db_tenant_id -> Uuid,
        secret -> Text,
        confirmed -> Bool,
        last_step -> Nullable<Int8>,
        created_at -> Timestamp,
    }
}

diesel::table! {
    recovery_codes (user_id, code_hash) {
        user_id -> Uuid,
        db_tenant_id -> Uuid,
        code_hash -> Bytea,
    }
}

diesel::table! {
    passkeys (id) {
        id -> Uuid,
        user_id -> Uuid,
        db_tenant_id -> Uuid,
        name -> Text,
        credential_id -> Bytea,
        credential -> Text,
        created_at -> Timestamp,
        last_used_at -> Nullable<Timestamp>,
    }
}

diesel::table! {
    webauthn_states (user_id, token_hash) {
        user_id -> Uuid,
        db_tenant_id -> Uuid,
        token_hash -> Bytea,
        state -> Text,
        expires_at -> Timestamp,
    }
}

diesel::joinable!(applications -> storages (storage_id));
diesel::joinable!(applications -> tenants (db_tenant_id));
diesel::joinable!(roles -> applications (application_id));
diesel::joinable!(roles -> tenants (db_tenant_id));
diesel::joinable!(roles -> users (user_id));
diesel::joinable!(storages -> tenants (db_tenant_id));
diesel::joinable!(users -> tenants (db_tenant_id));

diesel::allow_tables_to_appear_in_same_query!(applications, roles, storages, tenants, users,);
