"""Check public BytePCM PR signatures from a trusted checkout. No GitHub writes."""
from __future__ import annotations

import argparse
import base64
import hashlib
import http.client
import json
import re
import sys
from datetime import datetime, timezone
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
REPO = "ByteGath/BytePCM"
OWNER_ID = 128758182
VERSION = "1.0"
DIGEST = "f37254e78e56eb344e38ae7913600bd1176f4fa5dc10a66ded3fe85f1ea806e2"
HEAD = re.compile(r"[0-9a-f]{40}")
TRAILER = re.compile(r"(?im)^[ \t]*co[- ]?authored[- ]?by[ \t]*:")


class Blocked(Exception):
    """Evidence is missing, ambiguous or needs a separate rights review."""


def require(ok, reason):
    if not ok:
        raise Blocked(reason)


def agreement():
    data = (ROOT / "CLA.md").read_bytes().replace(b"\r\n", b"\n")
    require(hashlib.sha256(data).hexdigest() == DIGEST,
            "Local CLA text differs from the reviewed version. Check the trusted main branch.")
    return data


def statement(number, head):
    require(type(number) is int and number > 0 and isinstance(head, str) and HEAD.fullmatch(head),
            "Expected a positive PR number and a full lowercase commit ID.")
    return (f"I have read and agree to the BytePCM CLA v{VERSION} (SHA-256 {DIGEST}) "
            f"for {REPO}#{number} at {head}. I sign for my contributions and confirm "
            "my authority to grant these rights, including commercial relicensing.")


def account(person):
    require(isinstance(person, dict) and person.get("type") == "User",
            "An author is unlinked or not an individual account. Review rights separately.")
    uid, login = person.get("id"), person.get("login")
    require(type(uid) is int and uid > 0 and isinstance(login, str)
            and re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9-]{0,38}", login),
            "Invalid GitHub user identity.")
    return uid, login


def proposal(pr):
    require(isinstance(pr, dict) and pr.get("state") == "open", "Expected an open PR.")
    base = pr.get("base") or {}
    require(isinstance(base, dict) and base.get("ref") == "main"
            and isinstance(base.get("repo"), dict) and base["repo"].get("full_name") == REPO,
            "Only pull requests to ByteGath/BytePCM main are supported.")
    number = pr.get("number")
    require(isinstance(pr.get("head"), dict), "No proposed head.")
    head = pr["head"].get("sha")
    statement(number, head)
    return number, head


def evaluate(pr, commits, comments):
    """Verify the signature records. Legal authority still needs maintainer review."""
    number, head = proposal(pr)
    count = pr.get("commits")
    require(type(count) is int and 1 <= count <= 100 and isinstance(commits, list)
            and count == len(commits), "Incomplete or oversized commit list. Review manually.")
    authors = {}
    logins = {}

    def add_author(person):
        uid, name = account(person)
        require(authors.setdefault(uid, name) == name
                and logins.setdefault(name.lower(), uid) == uid,
                "Conflicting account information. Check again.")
        return uid

    add_author(pr.get("user"))
    ids = set()
    attribution = []
    for item in commits:
        require(isinstance(item, dict), "Invalid commit record.")
        sha = item.get("sha")
        require(isinstance(sha, str) and HEAD.fullmatch(sha) and sha not in ids,
                "Duplicate or missing commit ID.")
        ids.add(sha)
        details = item.get("commit")
        require(isinstance(details, dict) and isinstance(details.get("message"), str),
                "Missing commit message.")
        require(not TRAILER.search(details["message"]),
                "Co-author credit found. Verify all co-authors and their grants manually.")
        uid = add_author(item.get("author"))
        attribution.append({"commit": sha, "account_id": uid})
    require(commits[-1]["sha"] == head, "Head has changed. Check again.")
    expected = statement(number, head)
    signatures = {}
    require(isinstance(comments, list), "Missing comment list.")
    seen = set()
    for comment in comments:
        if not isinstance(comment, dict) or comment.get("body") != expected:
            continue
        user = comment.get("user")
        if not isinstance(user, dict) or user.get("type") != "User":
            continue
        uid, name = account(user)
        if authors.get(uid) != name:
            continue
        comment_id, created = comment.get("id"), comment.get("created_at")
        if type(comment_id) is not int or comment_id <= 0 or comment_id in seen:
            continue
        url = f"https://github.com/{REPO}/pull/{number}#issuecomment-{comment_id}"
        if comment.get("html_url") != url or not created or created != comment.get("updated_at"):
            continue
        try:
            if datetime.fromisoformat(created).tzinfo is None:
                continue
        except (TypeError, ValueError):
            continue
        seen.add(comment_id)
        signatures[uid] = {"account_id": uid, "login": name, "comment_id": comment_id,
                           "created_at": created, "url": url, "statement": expected}
    missing = sorted("@" + authors[uid] for uid in authors.keys() - signatures.keys())
    require(not missing, "Missing current, unedited signature from " + ", ".join(missing))
    return {"repository": REPO, "number": number, "head": head, "version": VERSION,
            "agreement_sha256": DIGEST, "commits": attribution,
            "signatures": [signatures[uid] for uid in sorted(signatures)]}


def get(path):
    """Read public REST data only. No redirects, credentials, or execution of PR code."""
    conn = http.client.HTTPSConnection("api.github.com", timeout=20)
    try:
        conn.request("GET", f"/repos/{REPO}/{path}",
                     headers={"Accept": "application/vnd.github+json", "User-Agent": "BytePCM-CLA"})
        resp = conn.getresponse()
        require(resp.status == 200, f"GitHub returned HTTP {resp.status}. No clearance.")
        body = resp.read(8_000_001)
        require(len(body) <= 8_000_000, "Oversized API response. Review manually.")
        return json.loads(body)
    finally:
        conn.close()


def pages(path, maximum):
    all_items = []
    for page in range(1, maximum + 1):
        batch = get(f"{path}?per_page=100&page={page}")
        require(isinstance(batch, list) and len(batch) <= 100, "Incomplete GitHub list.")
        all_items.extend(batch)
        if len(batch) < 100:
            return all_items
    raise Blocked("Too many results. Review manually.")


def live(number, show_only=False):
    require(type(number) is int and number > 0, "Invalid pull request number.")
    text = agreement()
    pr = get(f"pulls/{number}")
    found, head = proposal(pr)
    require(found == number, "Wrong pull request.")
    repo = pr["base"]["repo"]
    repo_id = repo.get("id")
    require((repo.get("owner") or {}).get("id") == OWNER_ID and type(repo_id) is int
            and repo_id > 0, "Unknown project owner or repository.")
    base = pr["base"].get("sha")
    require(isinstance(base, str) and HEAD.fullmatch(base), "Missing base commit.")
    actual = get(f"contents/CLA.md?ref={base}")
    require(actual.get("encoding") == "base64"
            and base64.b64decode(actual["content"]).replace(b"\r\n", b"\n") == text,
            "The current base agreement differs. Review it before proceeding.")
    if show_only:
        return statement(number, head)
    # Never combine pages of a changing commit list. A branch can move away
    # from a signed head and back while the API requests are in flight.
    count = pr.get("commits")
    require(type(count) is int and 1 <= count <= 100,
            "More than one page or invalid count. Inspect commit authors manually.")
    commits = get(f"pulls/{number}/commits?per_page=100")
    comments = pages(f"issues/{number}/comments", 20)
    report = evaluate(pr, commits, comments)
    # Check selected comments individually. A signer may have edited or removed
    # their comment while paginated results were being collected.
    for signed in report["signatures"]:
        comment = get(f"issues/comments/{signed['comment_id']}")
        require(comment.get("body") == signed["statement"]
                and comment.get("html_url") == signed["url"]
                and comment.get("id") == signed["comment_id"]
                and comment.get("created_at") == comment.get("updated_at") == signed["created_at"]
                and account(comment.get("user")) == (signed["account_id"], signed["login"]),
                "A comment changed during verification. Start again.")
    latest = get(f"pulls/{number}")
    require(proposal(latest) == (number, head) and latest["base"].get("sha") == base
            and latest["base"]["repo"].get("id") == repo_id
            and latest.get("commits") == len(commits)
            and account(latest.get("user")) == account(pr.get("user")),
            "The pull request changed while checking it. Start again.")
    report.update({"repository_id": repo_id, "base": base, "agreement": text.decode("utf-8"),
                   "checked_at": datetime.now(timezone.utc).isoformat()})
    return report


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("number", type=int)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--statement", action="store_true", help="Print the statement without posting it")
    mode.add_argument("--record", action="store_true", help="Save the checked public evidence locally")
    args = parser.parse_args()
    report = live(args.number, args.statement)
    if args.statement:
        print(report)
        return
    if args.record:
        folder = ROOT / ".local" / "cla-receipts"
        require(folder.resolve() == folder, "Use an unlinked local receipt folder.")
        folder.mkdir(exist_ok=True, parents=True)
        stamp = datetime.now(timezone.utc).strftime("%Y%m%dT%H%M%S%fZ")
        receipt = folder / f"pr-{args.number}-{report['head']}-{stamp}.json"
        with receipt.open("x", encoding="utf-8", newline="\n") as out:
            json.dump(report, out, indent=2)
            out.write("\n")
        print("Local evidence saved in .local/cla-receipts/" + receipt.name)
    print(f"Public comments match {len(report['signatures'])} accounts at {report['head']}.")
    print("Check authority, co-authors, provenance and licenses before approving.")


if __name__ == "__main__":
    try:
        main()
    except (Blocked, ValueError, TypeError, KeyError, AttributeError, OSError, http.client.HTTPException) as err:
        print("CLA review incomplete:", err, file=sys.stderr)
        sys.exit(1)
