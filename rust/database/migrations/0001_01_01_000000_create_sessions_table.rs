//! Laravel's database session store.
//!
//! Replaces Chalie 1.x's `auth_sessions` table (`schema.sql:74`), which stored a
//! bare token/expiry pair with no framework around it. Decision 19 keeps this
//! single-user, so the session table is still here — one user, one session
//! surface, no per-principal column.

laravel::session::table!();
