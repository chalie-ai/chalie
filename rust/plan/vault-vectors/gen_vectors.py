"""Emit v1-compatible vault cross-vectors using the real v1 primitives.

Run with the v1 venv: ~/dev/chalie/backend/.venv/bin/python gen_vectors.py vectors.json
"""

import json
import os
import sqlite3
import sys
from datetime import datetime, timezone

sys.path.insert(0, os.path.expanduser("~/dev/chalie/backend"))

from cryptography.exceptions import InvalidTag  # noqa: E402
from cryptography.hazmat.primitives import hashes  # noqa: E402
from cryptography.hazmat.primitives.ciphers.aead import AESGCM  # noqa: E402
from cryptography.hazmat.primitives.kdf.pbkdf2 import PBKDF2HMAC  # noqa: E402

ITERATIONS = 600_000
SALT = bytes.fromhex("000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f")
NONCE = bytes.fromhex("a0a1a2a3a4a5a6a7a8a9aaab")
DEK = bytes.fromhex(
    "00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff"
)

PASSWORDS = [
    ("p01", "correct horse battery staple"),
    ("p02", ""),
    ("p03", "über-κeÿ ☠️ 日本語"),
    ("p04", "x" * 200),
    ("p05", "pass\0word\n\t"),
]

PLAINTEXTS = [
    ("t01_empty", b""),
    ("t02_one", b"\x00"),
    ("t03_apikey", b"sk-abc123DEF456__secret"),
    ("t04_utf8", "mots de passe ☃ — 日本語".encode("utf-8")),
    ("t05_block", bytes(range(256)) * 4),
    ("t06_ten_k", os.urandom(1_025)),
    ("t07_all_zero", bytes(64)),
    ("t08_nul", b"a\x00b\x00c"),
]

CREATED_ATS = [
    ("bk01", datetime(2026, 6, 21, 21, 32, 1, 884282, tzinfo=timezone.utc)),
    ("bk02", datetime(2026, 5, 27, 21, 11, 27, 682_619, tzinfo=timezone.utc)),
    ("bk03", datetime(2026, 1, 1, 0, 0, 0, 5, tzinfo=timezone.utc)),
    ("bk04", datetime(2026, 12, 7, 23, 59, 59, 999999, tzinfo=timezone.utc)),
]


LIVE_DATABASES = [
    "~/.chalie/app/data/chalie-1.4.3.sqlite",
    "~/.chalie/app/data/chalie.sqlite",
]

LIVE_PASSWORDS = ["", "hunter2", "correct horse battery staple"]


def live_rows() -> list:
    rows = []
    for path in LIVE_DATABASES:
        database = os.path.expanduser(path)
        if not os.path.exists(database):
            continue
        con = sqlite3.connect(database)
        found = con.execute(
            "select kdf_salt, wrapped_dek, dek_nonce, kdf_iterations from vault_config where id = 1"
        ).fetchone()
        con.close()
        if found is None:
            continue
        salt, wrapped, nonce, iterations = found
        rows.append(
            {
                "id": "live_" + os.path.basename(database),
                "salt": salt.hex(),
                "wrapped_dek": wrapped.hex(),
                "dek_nonce": nonce.hex(),
                "iterations": int(iterations),
                "checks": [
                    {
                        "password": password,
                        "kek": derive(password, salt, int(iterations)).hex(),
                        "accepts": _opens(
                            derive(password, salt, int(iterations)), nonce, wrapped
                        ),
                    }
                    for password in LIVE_PASSWORDS
                ],
            }
        )
    return rows


def derive(password: str, salt: bytes, iterations: int = ITERATIONS) -> bytes:
    return PBKDF2HMAC(
        algorithm=hashes.SHA256(), length=32, salt=salt, iterations=iterations
    ).derive(password.encode("utf-8"))


def encrypt(key: bytes, nonce: bytes, pt: bytes) -> bytes:
    return AESGCM(key).encrypt(nonce, pt, None)


def decrypt(key: bytes, nonce: bytes, blob: bytes) -> bytes:
    return AESGCM(key).decrypt(nonce, blob, None)


def main() -> None:
    out_path = sys.argv[1] if len(sys.argv) > 1 else "vectors.json"

    kdfs = [
        {
            "id": pid,
            "password": password,
            "salt": SALT.hex(),
            "iterations": ITERATIONS,
            "kek": derive(password, SALT).hex(),
        }
        for pid, password in PASSWORDS
    ]

    kek_p01 = derive(PASSWORDS[0][1], SALT)
    aead = []
    for tid, pt in PLAINTEXTS:
        for label, key in (("kek", kek_p01), ("dek", DEK)):
            blob = encrypt(key, NONCE, pt)
            assert len(blob) == len(pt) + 16
            assert decrypt(key, NONCE, blob) == pt
            aead.append(
                {
                    "id": f"{tid}_{label}",
                    "key": key.hex(),
                    "nonce": NONCE.hex(),
                    "plaintext": pt.hex(),
                    "ciphertext": blob.hex(),
                    "blob": (NONCE + blob).hex(),
                    "length": len(blob),
                }
            )

    envelope = []
    for pid, password in PASSWORDS:
        salt = os.urandom(32)
        nonce = os.urandom(12)
        dek = os.urandom(32)
        kek = derive(password, salt)
        wrapped = encrypt(kek, nonce, dek)
        assert decrypt(kek, nonce, wrapped) == dek
        envelope.append(
            {
                "id": f"env_{pid}",
                "password": password,
                "salt": salt.hex(),
                "iterations": ITERATIONS,
                "nonce": nonce.hex(),
                "wrapped_dek": wrapped.hex(),
                "dek": dek.hex(),
            }
        )

    backup = []
    for bid, created in CREATED_ATS:
        salt = os.urandom(32)
        nonce = os.urandom(12)
        dek = os.urandom(32)
        kek = derive(PASSWORDS[0][1], salt)
        wrapped = encrypt(kek, nonce, dek)
        payload = {
            "kdf_salt": salt.hex(),
            "wrapped_dek": wrapped.hex(),
            "dek_nonce": nonce.hex(),
            "kdf_algorithm": "pbkdf2_sha256",
            "kdf_iterations": ITERATIONS,
            "created_at": created.isoformat(),
        }
        backup.append(
            {
                "id": bid,
                "salt": salt.hex(),
                "dek": dek.hex(),
                "wrapped_dek": wrapped.hex(),
                "nonce": nonce.hex(),
                "iterations": ITERATIONS,
                "created_at": created.isoformat(),
                "stamp": created.strftime("%Y%m%dT%H%M%S%f"),
                "filename": "vault_backup_"
                + created.strftime("%Y%m%dT%H%M%S%f")
                + ".json",
                "text": json.dumps(payload, indent=2),
            }
        )

    bad = []
    wrapped = encrypt(kek_p01, NONCE, DEK)
    tampered = bytearray(wrapped)
    tampered[-1] ^= 0x01
    bad.append(
        {
            "id": "neg_01_tampered_tag",
            "accepts": _opens(kek_p01, NONCE, bytes(tampered)),
            "key": kek_p01.hex(),
            "nonce": NONCE.hex(),
            "ciphertext": bytes(tampered).hex(),
        }
    )
    bad.append(
        {
            "id": "neg_02_wrong_kek",
            "accepts": _opens(derive("not the password", SALT), NONCE, wrapped),
            "key": derive("not the password", SALT).hex(),
            "nonce": NONCE.hex(),
            "ciphertext": wrapped.hex(),
        }
    )
    truncated = bytes(wrapped[:15])
    bad.append(
        {
            "id": "neg_03_short_blob",
            "accepts": False,
            "key": kek_p01.hex(),
            "nonce": NONCE.hex(),
            "ciphertext": truncated.hex(),
        }
    )

    doc = {
        "source": "cryptography from ~/dev/chalie/backend/.venv",
        "generated_by": "plan/vault-vectors/gen_vectors.py",
        "cryptography_version": __import__("cryptography").__version__,
        "kdf": {"algorithm": "pbkdf2_sha256", "dklen": 32, "salt": SALT.hex()},
        "kdfs": kdfs,
        "aead": aead,
        "envelope": envelope,
        "backup": backup,
        "negative": bad,
        "live": live_rows(),
    }
    with open(out_path, "w") as handle:
        json.dump(doc, handle, indent=1)
    print(
        f"wrote {out_path}: {len(kdfs)} kdf, {len(aead)} aead, {len(envelope)} "
        f"envelope, {len(backup)} backup, {len(bad)} negative, "
        f"{len(doc['live'])} live"
    )


def _opens(key: bytes, nonce: bytes, blob: bytes) -> bool:
    try:
        decrypt(key, nonce, blob)
        return True
    except InvalidTag:
        return False


if __name__ == "__main__":
    main()
