# tenet

## Overview

Tenet is a library for managing tenants, applications, and users in SaaS environments, written in Rust. The library provides a robust foundation for developing multi-tenant applications.

## Installation

```bash
cargo add stec_tenet
cargo add tokio --features macros,rt-multi-thread
```

Requirements:

- Rust 1.95 or later.
- PostgreSQL 13 or later (tested with 16), with a database of its own, see
  [Database](#database).
- OpenSSL only with the `webauthn` feature.

## Key Features

- **Multi-tenant Architecture**: Full support for SaaS applications with isolated tenants
- **User Management**: Passwords stored as Argon2id hashes
- **Role Management**: Flexible permission levels (Administrator, User)
- **Application registry**: which applications a tenant has and where their data lives
- **Data Storage**: PostgreSQL database as the primary data store

## Storage Options

A storage record says where the data of an application lives. Tenet stores it,
validates it and can create the place with `Tenant::provision_storage`:

| type | fields | provisioning |
|---|---|---|
| JSON file | `path` | creates `{}` below `TenetBuilder::storage_root` |
| SQLite database | `path` | creates an empty file below the storage root |
| PostgreSQL database | `connection_string` | creates the database |
| PostgreSQL schema | `connection_string`, `schema` | creates the schema |
| PostgreSQL table prefix | `connection_string`, `table_prefix` | checks the connection |

Schema names, table prefixes and database names must match
`^[a-z_][a-z0-9_]{0,62}$` and not start with `pg_`. Existing data is never
overwritten or deleted. Tenet does not read or write application data and does
no routing of requests. Replace the behaviour by implementing `StorageBackend`.

## Role Types

Users can have the following roles:

- **Administrator**: Comprehensive permissions
- **User**: Limited standard permissions

## Application Types

Currently, the following application type is supported:

- **Shop**: E-commerce application

## Password hashing

- **Argon2id** (19 MiB, two passes). Older hashes are upgraded at login.

## Example

```rust,no_run
use stec_tenet::{NewUser, Tenet, TenetError};

#[tokio::main]
async fn main() -> Result<(), TenetError> {
    let tenet = Tenet::try_new("postgres://user:password@localhost/mydb".to_string()).await?;

    let tenant = tenet.create_tenant("My Company".to_string()).await?;

    let user = NewUser::new("admin@example.com", "Admin User", "secure_password");
    let created_user = tenant.add_user(&user).await?;
    Ok(())
}
```

## Timestamps

All timestamps are [`jiff::civil::DateTime`](https://docs.rs/jiff) values in UTC
with microsecond precision. Add `jiff` to your own dependencies to work with them.
They serialize as `2026-01-02T03:04:05`, with 3 or 6 digits for a fraction of a
second.

## Async, pool and TLS

The API is asynchronous and needs a [Tokio](https://tokio.rs) runtime. Password
hashing and migrations run on Tokio's blocking threads. From synchronous code,
call it through `Runtime::block_on`.

`Tenet::builder` configures the connection pool (size 10 and a 30 s wait by
default), the encryption key, and whether migrations run on connect or later
through `Tenet::migrate`. Listings have `_page` variants taking a `Page`.

The connection uses [`diesel-async`](https://docs.rs/diesel-async) and
`tokio-postgres`, so `libpq` is not needed and the `PG*` environment variables
are not read. `sslmode` in the connection string may be `disable`, `prefer`
(default) or `require`. **Whenever TLS is used, the server certificate is
verified** against the certificates the operating system trusts, which is
stricter than `libpq`. For a private certificate authority or a self-signed
certificate pass your own `rustls::ClientConfig` to `TenetBuilder::tls_config`,
or use `sslmode=disable` on a trusted network.

Each `Tenet::new()` call builds its own independent database connection pool from
the connection string it is given. Creating multiple `Tenet` instances - even
with different connection strings, e.g. one per test - is safe: they do not
share state and do not interfere with one another.

Migrations run under a Postgres advisory lock, so many instances (threads,
processes or pods) can start at the same time against a fresh or freshly
upgraded database. `Tenet::new()` panics on failure; use `Tenet::try_new()` to
get a `Result<Tenet, TenetError>` instead. The connection string is logged with
its credentials redacted.

## Users, tenants and roles

A user account belongs to exactly one tenant. E-mail addresses are unique within
a tenant, so the same person can have separate accounts, with separate
passwords, in several tenants. Log in through the tenant:
`Tenet::get_tenants_by_email` finds the candidates, `Tenant::authenticate_user`
checks the password.

A user has at most one role per application. `Tenant::has_role` checks it;
`Administrator` includes `User`.

## Database

**Give Tenet a database of its own.** It creates the tables `tenants`, `users`,
`storages`, `applications`, `roles`, `user_tokens`, `sessions`, `totp`,
`recovery_codes`, `passkeys` and `webauthn_states` in the default schema and
records its migrations in diesel's `__diesel_schema_migrations`. In a database
shared with an application that has tables of those names, or diesel migrations of its own,
startup fails or migrations are silently skipped.

The role used to connect needs to create tables, functions and triggers, and the
`uuid-ossp` extension (on PostgreSQL 13 and later, `CREATE` on the database is
enough; the PostgreSQL contrib package must be installed).

## Secrets at rest

Storage connection strings usually contain credentials. They are encrypted with
XChaCha20-Poly1305 before they reach the database, bound to their record, and
need a key:

```rust,no_run
use stec_tenet::{EncryptionKey, Tenet, TenetError};

async fn connect() -> Result<Tenet, TenetError> {
    let hex = std::env::var("TENET_KEY").expect("TENET_KEY is not set");
    let key = EncryptionKey::from_hex(&hex)?;
    Tenet::try_new_with_key("postgres://localhost/tenet".to_string(), key).await
}
```

Generate a key with `openssl rand -hex 32` and keep it in a secret manager, apart
from the database and its backups. A lost key cannot be recovered. Key rotation
is not supported yet. `Debug` output and serialized values never contain the
connection string. Passwords are only stored as Argon2id hashes.

## Account lifecycle

- **E-mail verification and password reset:**
  `create_email_verification_token` / `verify_email` and
  `create_password_reset_token` / `reset_password_with_token`. Tokens are random,
  single-use, expire and are stored hashed. **Sending the mail is your
  application's job.**
- **Sessions:** `create_session` after a successful login,
  `authenticate_session` on each request, `revoke_session` or
  `revoke_user_sessions` to log out. Changing or resetting the password ends all
  sessions. Tenet stores no JWTs: every session can be revoked.
- **Disabling:** `disable_user` / `enable_user`.
- **Second factor (TOTP):** `start_totp_enrollment`, then `confirm_totp`, which
  returns single-use recovery codes. Needs an encryption key. Afterwards
  `authenticate_user` answers `Authentication::SecondFactorRequired`; finish with
  `complete_second_factor`. Note that `create_session` trusts its caller: call it
  only for a completed login.
- **Passkeys and security keys** (feature `webauthn`, needs OpenSSL): configure
  your domain with `TenetBuilder::webauthn` (or `Tenant::with_webauthn` per
  tenant), register with `start_passkey_registration` /
  `finish_passkey_registration` and log in with `start_passkey_authentication` /
  `finish_passkey_authentication`. `regenerate_recovery_codes` gives users
  without TOTP a way back in. Login without a password is not supported.

## Tenant isolation

All reads and writes through a `Tenant` handle are limited to that tenant:

- `add_*` always stores the handle's tenant ID. A `db_tenant_id` passed in is ignored.
- Referencing another tenant's storage, user or application returns
  `TenetError::NotFoundError`. Composite foreign keys enforce the same in the database.
- `delete_*` and `set_user_verified` return `TenetError::NotFoundError` if the
  tenant has no record with that ID.

Deciding who may call these methods is up to the application.

## Passwords

`NewUser` is the only type that carries a password. It cannot be serialized and
its `Debug` output is redacted. `User` contains neither password nor hash; check
a password with `Tenant::authenticate_user`.

`authenticate_user` answers unknown users and wrong passwords alike, in about the
same time. Ten failures in a row lock an account for 15 minutes
(`TenetBuilder::lockout`); this also lets a stranger lock someone out for that
time, so rate-limit by source address as well.
Accounts that still have an old Argon2i hash answer faster until their
next successful login.

Upgrading from 0.3.x? See [CHANGELOG.md](CHANGELOG.md).

## Upgrading

`Tenet` migrates its database on connect. Back it up first. A migration stops
without changing anything if existing data breaks a new rule; the
[CHANGELOG](CHANGELOG.md) explains how to find the rows. Older versions of the
library cannot use a migrated database.

## Testing

We use unit/integration tests. In order to run them you need `docker` running and have `cargo-nextest` installed. You can do this with:

```bash
> cargo install cargo-nextest --locked
```

To run the tests, use the following command:

```bash
> cargo nextest run
```

By default every test starts its own PostgreSQL container. To use one server for
all of them (it needs the right to create databases and enough connections), name
it without a database:

```bash
TENET_TEST_DATABASE_URL=postgres://postgres:postgres@localhost:5432 cargo nextest run
```

CI fails if line coverage drops below 80 %.

See [CONTRIBUTING.md](CONTRIBUTING.md) for what CI checks before a merge.

The minimum supported Rust version is 1.95.

## Dependency advisories

CI runs `cargo audit` on every change and weekly. Vulnerabilities fail the build.
One "unmaintained" warning is accepted:

- `astral-tokio-tar` (RUSTSEC-2026-0440): only used by the tests, through
  testcontainers.

## Releasing

A push to `master` only runs the tests. To release, set the version in
`Cargo.toml`, merge, then push a matching tag:

```bash
git tag v0.5.0
git push origin v0.5.0
```

The tag is published with crates.io [Trusted Publishing](https://crates.io/docs/trusted-publishing),
so no long-lived token is stored. This needs a one-time setup on crates.io:
add a trusted publisher for this repository with workflow `publish.yml` and
environment `crates-io`.

## Security and contributing

See [SECURITY.md](SECURITY.md) and [CONTRIBUTING.md](CONTRIBUTING.md).

## License

GPL-3.0-or-later, see [LICENSE](LICENSE).
