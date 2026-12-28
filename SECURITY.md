# Security policy

## Reporting a vulnerability

Please do not open a public issue. Report it privately through
[GitHub security advisories](https://github.com/stec-ug-haftungsbeschrankt/tenet/security/advisories/new).
Include the version, what an attacker can do and how to reproduce it.

## Supported versions

Only the latest release receives security fixes.

## What Tenet does and does not protect

- Calls through a `Tenant` handle are limited to that tenant. Deciding **who may
  call them** is the application's job; so is sending e-mail, rate limiting by
  source address and keeping session and reset tokens secret in transit.
- Passwords are stored as Argon2id hashes, tokens and recovery codes as SHA-256
  hashes of random values, connection strings and TOTP secrets encrypted with
  the application's key.
- E-mail addresses and names are stored in plain text.
