import json
import os
import sqlite3
import sys

sys.path.insert(0, "/Users/dylangrech/dev/chalie/backend/.venv/lib/python3.12/site-packages")
from cryptography.hazmat.primitives.ciphers.aead import AESGCM
import hashlib

db = "/Users/dylangrech/.chalie/app/data/chalie-1.4.3.sqlite"
con = sqlite3.connect(db)
row = con.execute(
    "select kdf_salt, kdf_algorithm, kdf_iterations, wrapped_dek, dek_nonce, created_at, updated_at from vault_config where id = 1"
).fetchone()
if row is None:
    print("LIVE: no vault_config row")
    sys.exit(0)
salt, alg, iters, wrapped, nonce, created, updated = row
salt = bytes.fromhex(salt) if isinstance(salt, str) else bytes(salt)
wrapped = bytes.fromhex(wrapped) if isinstance(wrapped, str) else bytes(wrapped)
nonce = bytes.fromhex(nonce) if isinstance(nonce, str) else bytes(nonce)
print(f"LIVE salt={len(salt)}B alg={alg} iters={iters} wrapped={len(wrapped)}B nonce={len(nonce)}B")
print(f"LIVE created={created} updated={updated}")
print(f"LIVE salt_hex_prefix={salt.hex()[:16]} wrapped_hex_prefix={wrapped.hex()[:16]}")
print("LIVE secrets rows:", con.execute("select count(*) from vault_secrets").fetchone()[0])
print("LIVE vault_secrets cols:", [c[1] for c in con.execute("pragma table_info(vault_secrets)")])

vectors = json.load(open("/Users/dylangrech/dev/chalie-rust/rust/plan/vault-vectors/vectors.json"))
candidates = {e["password"] for e in vectors["envelope"]} | {e["password"] for e in vectors["kdfs"] if "password" in e}
candidates |= {"", "hunter2", "chalie", "Chalie", "password", "12345678", "vault", "grck", "malta"}
hits = []
for pw in sorted(candidates):
    kek = hashlib.pbkdf2_hmac("sha256", pw.encode(), salt, int(iters), dklen=32)
    try:
        dek = AESGCM(kek).decrypt(nonce, wrapped, None)
    except Exception:
        continue
    hits.append((pw, dek))
    print(f"MATCH password={pw!r} dek_prefix={dek[:4].hex()}")
    print(f"MATCH kek_prefix={kek[:4].hex()} dek_len={len(dek)}")
if not hits:
    print(f"NOMATCH tried {len(candidates)} candidates: {sorted(candidates)}")

backup_dir = "/Users/dylangrech/.chalie/app/data/secure"
names = sorted(n for n in os.listdir(backup_dir) if n.startswith("vault_backup_"))
print(f"BACKUPS {len(names)} newest={names[-1] if names else None}")
for name in names:
    with open(os.path.join(backup_dir, name)) as handle:
        raw = handle.read()
    doc = json.loads(raw)
    bsalt = bytes.fromhex(doc["kdf_salt"])
    bwrap = bytes.fromhex(doc["wrapped_dek"])
    bnonce = bytes.fromhex(doc["dek_nonce"])
    print(
        f"  {name} salt={bsalt.hex()[:16]} wrapped={bwrap.hex()[:16]} nonce={bnonce.hex()[:16]} "
        f"fields={sorted(doc)} live_match={bsalt == salt and bwrap == wrapped and bnonce == nonce}"
    )
    for pw, _ in hits:
        kek = hashlib.pbkdf2_hmac("sha256", pw.encode(), bsalt, int(doc["kdf_iterations"]), dklen=32)
        try:
            print(f"  backup pw={pw!r} dek_prefix={AESGCM(kek).decrypt(bnonce, bwrap, None).hex()[:8]}")
        except Exception as exc:
            print(f"  backup unwrap pw={pw!r} {type(exc).__name__}")
    break
