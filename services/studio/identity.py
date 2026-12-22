"""Optional workforce integration. No shared default issuer, keys or credentials."""

import hmac
import os
from dataclasses import dataclass
from pathlib import Path

from fastapi import Header, HTTPException
from pydantic import BaseModel, ConfigDict, Field
from store import audit, require

SCHEMA = "urn:ietf:params:scim:schemas:core:2.0:User"
SUBJECT = r"[A-Za-z0-9._@-]{1,128}"


@dataclass(frozen=True)
class Issuer:
    issuer: str
    audience: str
    public_key: bytes

    def validate(self, token, subject):
        import jwt

        try:
            values = jwt.decode(
                token,
                self.public_key,
                algorithms=["RS256"],
                issuer=self.issuer,
                audience=self.audience,
                options={"require": ["iat", "exp", "iss", "aud", "sub"]},
            )
        except jwt.InvalidTokenError:
            raise HTTPException(403, "Invalid access token") from None
        if values["sub"] != subject:
            raise HTTPException(403, "Wrong account")
        return values["exp"]

    @classmethod
    def configured(cls):
        issuer = os.getenv("KEHPT_OIDC_ISSUER")
        audience = os.getenv("KEHPT_OIDC_AUDIENCE")
        path = os.getenv("KEHPT_OIDC_PUBLIC_KEY")
        if not any((issuer, audience, path)):
            return None
        require(
            issuer and issuer.startswith("https://") and audience and path,
            "Configure the entire issuer profile",
        )
        return cls(issuer, audience, Path(path).read_bytes())


class Member(BaseModel):
    model_config = ConfigDict(extra="forbid")
    schemas: list[str] = [SCHEMA]
    userName: str = Field(pattern="^" + SUBJECT + "$")
    active: bool = True


def install(api, vault, secret):
    """Small SCIM User subset. Opaque provider subject is the sole userName."""
    if not secret:
        return
    require(len(secret) >= 32 and secret.isascii(), "Use a strong provisioning secret")

    def check(header):
        if not hmac.compare_digest(header.encode(), ("Bearer " + secret).encode()):
            raise HTTPException(403, "Unauthorized")

    def user(subject, active):
        return {
            "schemas": [SCHEMA],
            "id": subject,
            "userName": subject,
            "active": bool(active),
        }

    def update(member, create):
        if member.schemas != [SCHEMA]:
            raise HTTPException(400, "Only core users supported")
        sub = member.userName
        with vault.connect() as db:
            db.execute("BEGIN IMMEDIATE")
            previous = db.execute(
                "SELECT 1 FROM people WHERE subject=?", (sub,)
            ).fetchone()
            if create and previous:
                raise HTTPException(409, "Account exists")
            if not create and not previous:
                raise HTTPException(404, "Account not found")
            db.execute(
                "INSERT OR REPLACE INTO people VALUES(?,?)", (sub, member.active)
            )
            if not member.active:
                db.execute("UPDATE grants SET enabled=0 WHERE subject=?", (sub,))
                db.execute(
                    "DELETE FROM sessions WHERE grant_id IN (SELECT id FROM grants WHERE subject=?)",
                    (sub,),
                )
            audit(db, "provisioner", "account", user(sub, member.active))
        return user(sub, member.active)

    @api.get("/scim/v2/Users/{subject}")
    def read_user(subject: str, authorization: str = Header(default="")):
        check(authorization)
        with vault.connect() as db:
            r = db.execute(
                "SELECT active FROM people WHERE subject=?", (subject,)
            ).fetchone()
            if not r:
                raise HTTPException(404, "Account not found")
            return user(subject, r[0])

    @api.post("/scim/v2/Users", status_code=201)
    def create(member: Member, authorization: str = Header(default="")):
        check(authorization)
        return update(member, True)

    @api.put("/scim/v2/Users/{subject}")
    def replace(subject: str, member: Member, authorization: str = Header(default="")):
        check(authorization)
        if subject != member.userName:
            raise HTTPException(400, "Subject mismatch")
        return update(member, False)
