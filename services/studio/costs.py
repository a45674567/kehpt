"""Per-workspace USD forecasts and conservative rclone read reservations."""

import json
import re
from datetime import UTC, datetime
from pathlib import Path

from store import audit, require, snapshot

DEFAULT_PART = 64 * 1024 * 1024
KEYS = {
    "storageUsdPerGBMonth",
    "egressUsdPerGB",
    "readUsdPer1000",
    "monthlyPullLimitUsd",
}
NANO = 1_000_000_000


def month():
    return datetime.now(UTC).strftime("%Y-%m")


def money(value):
    return f"{value // NANO}.{value % NANO:09d}"


def micros(value):
    require(
        isinstance(value, str)
        and re.fullmatch(r"(0|[1-9][0-9]{0,6})(\.[0-9]{1,6})?", value),
        "Supply nonnegative USD strings with at most six decimal places",
    )
    units, _, fraction = value.partition(".")
    return int(units) * 1_000_000 + int(fraction.ljust(6, "0"))


def rates(card):
    require(
        isinstance(card, dict) and set(card) == KEYS,
        "Expected exactly the four USD rate card fields",
    )
    return {k: micros(v) for k, v in card.items()}


def unique(pairs):
    require(len(dict(pairs)) == len(pairs), "Duplicate rate field")
    return dict(pairs)


def load(path):
    card = json.loads(Path(path).read_text(encoding="utf-8"), object_pairs_hook=unique)
    rates(card)
    return card


def configure(vault, card):
    rates(card)
    with vault.connect() as db:
        db.execute("BEGIN IMMEDIATE")
        db.execute("INSERT OR REPLACE INTO pull_rates VALUES(1,?)", (json.dumps(card),))
        audit(db, "operator", "pull-rates", card)
    return status(vault)


def state(db, period):
    row = db.execute("SELECT card FROM pull_rates WHERE id=1").fetchone()
    usage = db.execute(
        "SELECT * FROM pull_usage WHERE period=? ORDER BY category", (period,)
    ).fetchall()
    return json.loads(row[0]) if row else None, usage, sum(r["charged"] for r in usage)


def status(vault):
    period = month()
    with vault.connect() as db:
        db.execute("BEGIN")
        card, usage, spent = state(db, period)
    limit = micros(card["monthlyPullLimitUsd"]) * 1000 if card else None
    return {
        "periodUTC": period,
        "rates": card,
        "reservedUsd": money(spent),
        "remainingUsd": money(max(0, limit - spent)) if card else None,
        "usage": [
            {
                "category": r["category"],
                "operations": r["calls"],
                "requestedBytes": r["requested"],
                "reservedUsd": money(r["charged"]),
            }
            for r in usage
        ],
    }


def validate_part(size):
    require(
        type(size) is int and 65536 <= size <= DEFAULT_PART,
        "Use a part size between 65536 and 67108864 bytes",
    )


def parts(size, block):
    """Count ranges arithmetically, even for large declared file sizes."""
    full, tail = divmod(size, block)
    if full:
        yield block, full
    if tail:
        yield tail, 1


def requests(manifest, sizes, block):
    # A size probe and one read for each of two manifest checks.
    yield 0, 2
    yield manifest, 2
    for size in sizes:
        yield 0, 1
        yield from parts(size, block)


def byte_charge(size, rate):
    # USD micro-units per decimal GB -> nanodollars, round up per range.
    return (size * rate + 999_999) // 1_000_000


def estimate(price, groups):
    count = volume = egress = 0
    for size, n in groups:
        count += n
        volume += size * n
        egress += byte_charge(size, price["egressUsdPerGB"]) * n
    reads = count * price["readUsdPer1000"]
    return count, volume, egress, reads


def forecast(path, card, *, months=1, copies=1, downloads=1, part_bytes=DEFAULT_PART):
    """Estimate full independent deliveries, excluding retries and preliminary dry runs."""
    validate_part(part_bytes)
    require(months > 0 and copies > 0 and downloads >= 0, "Invalid forecast quantities")
    price = rates(card)
    data, _, project, files = snapshot(Path(path).absolute())
    sizes = [int(f["size"]) for f in files]
    stored = (len(data) + sum(sizes)) * copies
    storage = byte_charge(stored * months, price["storageUsdPerGBMonth"])
    count, volume, egress, reads = estimate(
        price, requests(len(data), sizes, part_bytes)
    )
    return {
        "revision": project["revision"],
        "rates": card,
        "months": months,
        "copies": copies,
        "fullDownloads": downloads,
        "partBytes": part_bytes,
        "storedBytes": stored,
        "readOperations": count * downloads,
        "downloadBytes": volume * downloads,
        "storageUsd": money(storage),
        "egressUsd": money(egress * downloads),
        "readsUsd": money(reads * downloads),
        "onePullUsd": money(egress + reads),
        "totalUsd": money(storage + (egress + reads) * downloads),
    }


def check(vault, groups, *, category=None):
    """Quote or reserve. A reservation commits BEFORE starting the external read."""
    with vault.connect() as db:
        db.execute("BEGIN IMMEDIATE" if category else "BEGIN")
        period = month()
        card, _, spent = state(db, period)
        if not card:
            return None
        price = rates(card)
        count, volume, egress, reads = estimate(price, groups)
        total = egress + reads
        limit = price["monthlyPullLimitUsd"] * 1000
        allowed = limit > 0 and spent + total <= limit
        if category:
            require(allowed, "Monthly pull limit exceeded")
            db.execute(
                """INSERT INTO pull_usage VALUES(?,?,?,?,?)
                ON CONFLICT(period,category) DO UPDATE SET
                calls=calls+excluded.calls,requested=requested+excluded.requested,charged=charged+excluded.charged""",
                (period, category, count, volume, total),
            )
        return {
            "periodUTC": period,
            "estimatedUsd": money(total),
            "withinLimit": allowed,
            "availableBeforeUsd": money(max(0, limit - spent)),
        }


def commands(sub):
    actions = sub.add_parser(
        "costs", help="Estimate storage and bound modeled pull costs"
    ).add_subparsers(dest="action", required=True)
    actions.add_parser(
        "set", help="Install a USD rate card, retaining past reservations"
    ).add_argument("rates")
    actions.add_parser("status", help="Show rates and this UTC month's reservations")
    plan = actions.add_parser(
        "forecast", help="Offline forecast from a package list and rates"
    )
    plan.add_argument("manifest")
    plan.add_argument("--rates", required=True)
    plan.add_argument("--months", type=int, default=1)
    plan.add_argument("--copies", type=int, default=1)
    plan.add_argument("--downloads", type=int, default=1)
    plan.add_argument("--part-bytes", type=int, default=DEFAULT_PART)


def run(vault, a):
    if a.action == "status":
        return status(vault)
    card = load(a.rates)
    if a.action == "set":
        return configure(vault, card)
    return forecast(
        a.manifest,
        card,
        months=a.months,
        copies=a.copies,
        downloads=a.downloads,
        part_bytes=a.part_bytes,
    )
