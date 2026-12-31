# Changelog

## Unreleased

### Changed

- A concurrency test no longer times out on slow or busy machines ([#74]).

## 0.5.0

### Fixed

- The down migrations can be run again ([#22]).
- An unknown username returns `NotFoundError` instead of panicking, and unknown
  values in the database return the new `InvalidData` error ([#20]).
- Tenants, users and applications with related data can be deleted; related
  records are removed with them. Deleting a storage that is in use returns the
  new `InUse` error ([#21]).
- `updated_at` is set, in UTC, whenever a record changes ([#28]).

### Breaking changes

- `chrono` is replaced by `jiff`: all public timestamps are
  `jiff::civil::DateTime` (before: `chrono::NaiveDateTime`), still in UTC, and
  their serialized form is unchanged. Lifetimes of tokens and sessions that end
  after the year 9999 are rejected ([#70]).
- Errors are no longer swallowed: `get_tenant_ids`, `get_users`, `get_user_ids`,
  `get_applications`, `get_storages`, `get_roles` and `contains_username` return a
  `Result`; `get_tenant_by_id` returns `Result<Tenant, _>` instead of an `Option` ([#31]).
- `TenetError` is `#[non_exhaustive]`, has a new `AlreadyExists` variant, reports
  missing rows as `NotFoundError` and includes the cause in its message ([#31]).
- `Tenant::authenticate_user` returns `Result<Option<User>, TenetError>`, so a
  database failure is no longer reported as wrong credentials ([#19]).
- `User::username` is removed; it always equalled `email` ([#29]).
- Invalid input returns the new `Validation` error: e-mail addresses must be
  plausible, names and tenant titles non-empty, passwords 8 characters to 128
  bytes long. E-mail addresses are stored in lower case and compared without
  regard to case. The migration stops if existing addresses differ only in case;
  find them with `SELECT lower(btrim(email)) FROM users GROUP BY 1 HAVING count(*) > 1;` ([#29]).
- A user has at most one role per application. `Role::user_id`,
  `Role::application_id` and `db_tenant_id` of all types are no longer `Option`s.
  The migration stops, without changing anything, if rows lack a tenant or
  reference or if duplicate assignments exist; find the latter with
  `SELECT user_id, application_id FROM roles GROUP BY 1, 2 HAVING count(*) > 1;` ([#30]).
- E-mail addresses are unique per tenant instead of globally.
  `Tenet::get_tenant_by_username` and `get_tenant_id_by_username` are replaced
  by `get_tenants_by_email` ([#34]).
- Storage connection strings are stored encrypted and need a key, see
  `Tenet::try_new_with_key`; plaintext values are encrypted on the first start
  with a key. `Storage` no longer serializes `connection_string` ([#17]).
- The API is asynchronous (Tokio) and uses `diesel-async` instead of `libpq` and
  r2d2: add `.await`. `PG*` environment variables are no longer read, and TLS
  connections verify the server certificate ([#39]).
- Accounts are locked for 15 minutes after ten failed logins; see
  `TenetBuilder::lockout`. A new password ends the user's sessions ([#33]).
- `authenticate_user` returns `Authentication` instead of `Option<User>`, so a
  required second factor cannot be overlooked ([#33]).
- `add_storage` and `update_storage` require exactly the fields of the storage
  type and plain identifiers for schema and table prefix ([#35]).
- `encryption_modes::EncryptionModes` is now
  `password_hash_algorithm::PasswordHashAlgorithm`, and the field
  `encryption_mode` of `User` and `NewUser` is `password_hash_algorithm` ([#36]).

### Security

- Passwords in the query of a connection string are no longer logged ([#25]).
- A `Tenant` created with `Tenant::new` or deserialized never opens a database
  connection (before, it used the `PG*` environment variables); its methods
  return `NotConnected` ([#26]).
- Passwords are hashed with Argon2id (19 MiB). Existing hashes keep working and
  are upgraded at the next successful login ([#18]).
- `authenticate_user` takes about as long for unknown users as for known ones
  ([#19]).
- The published crate contains only sources, migrations and documentation; `.env`
  and the outdated `test.json` are removed from the repository ([#37]).
- `cargo audit` runs in CI; the accepted advisories are documented ([#38]).

### Added

- `Tenant::has_role` and `Tenant::get_roles_for_application` ([#34]).
- `Tenant::change_password`, `reset_password`, `update_user_profile`,
  `change_email`, `set_role`, `update_storage` and `update_application` ([#23]).
- `Tenet::builder` (pool size, timeout, TLS, separate migrations), `_page`
  variants of the listings and `get_tenants_by_title` ([#39]).
- E-mail verification and password reset tokens, database sessions, disabling of
  accounts and lockout after failed logins ([#33]).
- TOTP as a second factor, with recovery codes ([#33]).
- Passkeys and security keys as a second factor, feature `webauthn` ([#33]).
- `Tenant::provision_storage`, the `StorageBackend` trait and `TenetBuilder::storage_root` ([#35]).
- Complete API documentation, LICENSE, SECURITY.md and CONTRIBUTING.md ([#36]).

### Changed

- Documented that Tenet needs its own database ([#32]).
- Tests run on PostgreSQL 16; CI reports coverage with a floor of 80 % ([#24]).

[#22]: https://github.com/stec-ug-haftungsbeschrankt/tenet/issues/22
[#31]: https://github.com/stec-ug-haftungsbeschrankt/tenet/issues/31
[#20]: https://github.com/stec-ug-haftungsbeschrankt/tenet/issues/20
[#21]: https://github.com/stec-ug-haftungsbeschrankt/tenet/issues/21
[#28]: https://github.com/stec-ug-haftungsbeschrankt/tenet/issues/28
[#25]: https://github.com/stec-ug-haftungsbeschrankt/tenet/issues/25
[#26]: https://github.com/stec-ug-haftungsbeschrankt/tenet/issues/26
[#18]: https://github.com/stec-ug-haftungsbeschrankt/tenet/issues/18
[#19]: https://github.com/stec-ug-haftungsbeschrankt/tenet/issues/19
[#29]: https://github.com/stec-ug-haftungsbeschrankt/tenet/issues/29
[#30]: https://github.com/stec-ug-haftungsbeschrankt/tenet/issues/30
[#34]: https://github.com/stec-ug-haftungsbeschrankt/tenet/issues/34
[#23]: https://github.com/stec-ug-haftungsbeschrankt/tenet/issues/23
[#17]: https://github.com/stec-ug-haftungsbeschrankt/tenet/issues/17
[#37]: https://github.com/stec-ug-haftungsbeschrankt/tenet/issues/37
[#38]: https://github.com/stec-ug-haftungsbeschrankt/tenet/issues/38
[#32]: https://github.com/stec-ug-haftungsbeschrankt/tenet/issues/32
[#24]: https://github.com/stec-ug-haftungsbeschrankt/tenet/issues/24
[#39]: https://github.com/stec-ug-haftungsbeschrankt/tenet/issues/39
[#33]: https://github.com/stec-ug-haftungsbeschrankt/tenet/issues/33
[#35]: https://github.com/stec-ug-haftungsbeschrankt/tenet/issues/35
[#36]: https://github.com/stec-ug-haftungsbeschrankt/tenet/issues/36
[#74]: https://github.com/stec-ug-haftungsbeschrankt/tenet/issues/74
[#70]: https://github.com/stec-ug-haftungsbeschrankt/tenet/issues/70

## 0.4.0

### Security

- `delete_user`, `delete_application`, `delete_storage` and `delete_role` only
  affect records of their own tenant ([#13]).
- `add_*` always uses the tenant of the handle and rejects references to records
  of other tenants; the database enforces this with composite foreign keys ([#14]).
- Password hashes are no longer part of any public type ([#15]).

### Fixed

- `set_user_verified` now sets `email_verified` ([#16]).

### Breaking changes

- `Tenant::add_user` takes a `NewUser` instead of a `User`. The separate
  `username` argument is gone; it was never stored (the username is the e-mail).
- `User::new`, `User::password` and `User::verify_password` are removed. Use
  `NewUser::new` and `Tenant::authenticate_user`.
- `Tenant::set_user_verified` returns `Result<(), TenetError>` instead of `bool`.
- `delete_*` and `Tenet::delete_tenant` return `TenetError::NotFoundError` for
  unknown IDs instead of `Ok(())`.

### Upgrading

A new migration adds the composite foreign keys. It runs, as usual, in
`Tenet::new` / `Tenet::try_new`. If existing rows reference another tenant, the
migration stops with a message that starts with
`tenet: cross-tenant references found` and changes nothing. Find the rows with:

```sql
SELECT a.* FROM applications a JOIN storages s ON s.id = a.storage_id
WHERE a.db_tenant_id IS NOT NULL AND s.db_tenant_id IS DISTINCT FROM a.db_tenant_id;

SELECT r.* FROM roles r JOIN users u ON u.id = r.user_id
WHERE r.db_tenant_id IS NOT NULL AND u.db_tenant_id IS DISTINCT FROM r.db_tenant_id;

SELECT r.* FROM roles r JOIN applications a ON a.id = r.application_id
WHERE r.db_tenant_id IS NOT NULL AND a.db_tenant_id IS DISTINCT FROM r.db_tenant_id;
```

Such rows may have been created by exploiting [#14], so check them before you
delete or reassign them. The migration cannot detect records that were created
entirely inside a foreign tenant (for example an unexpected administrator):
review users and roles if untrusted input reached `add_*`. Password hashes may
also have ended up in logs or API responses ([#15]).

[#13]: https://github.com/stec-ug-haftungsbeschrankt/tenet/issues/13
[#14]: https://github.com/stec-ug-haftungsbeschrankt/tenet/issues/14
[#15]: https://github.com/stec-ug-haftungsbeschrankt/tenet/issues/15
[#16]: https://github.com/stec-ug-haftungsbeschrankt/tenet/issues/16
