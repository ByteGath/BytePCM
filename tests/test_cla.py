from __future__ import annotations

import hashlib
import base64
from unittest.mock import patch
from pathlib import Path
import re
import sys
import unittest

ROOT = Path(__file__).resolve().parents[1]
CLA_PATH = ROOT / "CLA.md"

sys.path.insert(0, str(ROOT / "scripts"))
import cla  # noqa: E402

REPO_FULL_NAME = "ByteGath/BytePCM"
PR_NUMBER = 42
OTHER_PR_NUMBER = 41
HEAD_SHA = "a" * 40
PREV_SHA = "b" * 40
TS_CREATED = "2026-12-24T10:00:00Z"
TS_UPDATED = "2026-12-24T10:05:00Z"

ALICE = {"id": 101, "login": "Alice", "type": "User"}
BOB = {"id": 202, "login": "Bob", "type": "User"}
CAROL = {"id": 303, "login": "Carol", "type": "User"}
BOT = {"id": 909, "login": "helper[bot]", "type": "Bot"}


def make_pr(
    *,
    number: int = PR_NUMBER,
    state: str = "open",
    user: dict | None = ALICE,
    head_sha: str = HEAD_SHA,
    base_ref: str = "main",
    repo_full_name: str = REPO_FULL_NAME,
    commits_count: int = 1,
) -> dict:
    return {
        "number": number,
        "state": state,
        "user": None if user is None else dict(user),
        "head": {"sha": head_sha},
        "base": {
            "ref": base_ref,
            "repo": {"full_name": repo_full_name},
        },
        "commits": commits_count,
    }


def make_commit(
    *,
    sha: str = HEAD_SHA,
    author: dict | None = ALICE,
    message: str = "Add synthetic test fixture",
) -> dict:
    return {
        "sha": sha,
        "author": None if author is None else dict(author),
        "commit": {"message": message},
    }


def make_comment(
    *,
    comment_id: int = 1001,
    user: dict | None = ALICE,
    body: str | None = None,
    created_at: str = TS_CREATED,
    updated_at: str = TS_CREATED,
    pr_number: int = PR_NUMBER,
    repo_full_name: str = REPO_FULL_NAME,
    html_url: str | None = None,
) -> dict:
    resolved_body = cla.statement(pr_number, HEAD_SHA) if body is None else body
    resolved_url = (
        f"https://github.com/{repo_full_name}/pull/{pr_number}#issuecomment-{comment_id}"
        if html_url is None
        else html_url
    )
    return {
        "id": comment_id,
        "user": None if user is None else dict(user),
        "body": resolved_body,
        "created_at": created_at,
        "updated_at": updated_at,
        "html_url": resolved_url,
    }


class ClaVerificationTests(unittest.TestCase):
    def test_statement_matches_cla_md(self) -> None:
        digest = hashlib.sha256(CLA_PATH.read_bytes().replace(b'\r\n', b'\n')).hexdigest()
        expected = (
            f"I have read and agree to the BytePCM CLA v1.0 (SHA-256 {digest}) "
            f"for {REPO_FULL_NAME}#{PR_NUMBER} at {HEAD_SHA}. "
            "I sign for my contributions and confirm my authority to grant these "
            "rights, including commercial relicensing."
        )
        self.assertEqual(cla.statement(PR_NUMBER, HEAD_SHA), expected)
        clause = CLA_PATH.read_text(encoding="utf-8")
        self.assertIn(expected, clause.replace("[agreement digest]", digest)
                      .replace("[number]", str(PR_NUMBER)).replace("[head commit]", HEAD_SHA))

    def test_single_author_happy_path(self) -> None:
        result = cla.evaluate(
            make_pr(),
            [make_commit()],
            [make_comment()],
        )
        self.assertIsInstance(result, dict)
        signatures = result["signatures"]
        self.assertIsInstance(signatures, list)
        self.assertEqual(len(signatures), 1)
        self.assertIs(type(signatures[0]["account_id"]), int)
        self.assertEqual(signatures[0]["account_id"], ALICE["id"])

    def test_two_distinct_authors_succeed_when_both_sign(self) -> None:
        result = cla.evaluate(
            make_pr(commits_count=2),
            [
                make_commit(sha=PREV_SHA, author=ALICE, message="Initial change"),
                make_commit(sha=HEAD_SHA, author=BOB, message="Follow-up change"),
            ],
            [
                make_comment(comment_id=1001, user=ALICE),
                make_comment(comment_id=1002, user=BOB),
            ],
        )
        account_ids = sorted(entry["account_id"] for entry in result["signatures"])
        self.assertEqual(account_ids, [ALICE["id"], BOB["id"]])

    def test_submitter_without_own_commit_succeeds_when_both_sign(self) -> None:
        result = cla.evaluate(
            make_pr(user=ALICE, commits_count=1),
            [make_commit(sha=HEAD_SHA, author=BOB)],
            [
                make_comment(comment_id=1001, user=ALICE),
                make_comment(comment_id=1002, user=BOB),
            ],
        )
        account_ids = sorted(entry["account_id"] for entry in result["signatures"])
        self.assertEqual(account_ids, [ALICE["id"], BOB["id"]])

    def test_repeated_author_requires_single_signature(self) -> None:
        result = cla.evaluate(
            make_pr(commits_count=2),
            [
                make_commit(sha=PREV_SHA, author=ALICE, message="First commit"),
                make_commit(sha=HEAD_SHA, author=ALICE, message="Second commit"),
            ],
            [make_comment(comment_id=1001, user=ALICE)],
        )
        account_ids = [entry["account_id"] for entry in result["signatures"]]
        self.assertEqual(account_ids, [ALICE["id"]])

    def test_rejects_closed_pr(self) -> None:
        with self.assertRaises(cla.Blocked):
            cla.evaluate(
                make_pr(state="closed"),
                [make_commit()],
                [make_comment()],
            )

    def test_rejects_wrong_base_repo(self) -> None:
        with self.assertRaises(cla.Blocked):
            cla.evaluate(
                make_pr(repo_full_name="OtherOrg/BytePCM"),
                [make_commit()],
                [make_comment()],
            )

    def test_rejects_wrong_base_branch(self) -> None:
        with self.assertRaises(cla.Blocked):
            cla.evaluate(
                make_pr(base_ref="develop"),
                [make_commit()],
                [make_comment()],
            )

    def test_rejects_malformed_pr(self) -> None:
        missing_user = make_pr()
        del missing_user["user"]

        missing_head = make_pr()
        del missing_head["head"]

        for label, bad_pr in (
            ("missing_user", missing_user),
            ("missing_head", missing_head),
            ("not_a_dict", "invalid"),
        ):
            with self.subTest(case=label):
                with self.assertRaises(cla.Blocked):
                    cla.evaluate(bad_pr, [make_commit()], [make_comment()])  # type: ignore[arg-type]

    def test_rejects_invalid_head_sha(self) -> None:
        for label, bad_sha in (
            ("uppercase", "A" * 40),
            ("short", "a" * 39),
            ("non_hex", "g" * 40),
        ):
            with self.subTest(case=label):
                with self.assertRaises(cla.Blocked):
                    cla.evaluate(
                        make_pr(head_sha=bad_sha),
                        [make_commit(sha=bad_sha)],
                        [make_comment(body=cla.statement(PR_NUMBER, HEAD_SHA))],
                    )

    def test_rejects_empty_commits(self) -> None:
        with self.assertRaises(cla.Blocked):
            cla.evaluate(make_pr(commits_count=0), [], [make_comment()])

    def test_rejects_commit_count_mismatch(self) -> None:
        with self.assertRaises(cla.Blocked):
            cla.evaluate(make_pr(commits_count=2), [make_commit()], [make_comment()])

    def test_rejects_head_sha_mismatch(self) -> None:
        with self.assertRaises(cla.Blocked):
            cla.evaluate(
                make_pr(head_sha=HEAD_SHA),
                [make_commit(sha=PREV_SHA)],
                [make_comment()],
            )

    def test_rejects_malformed_commit(self) -> None:
        missing_message = make_commit()
        missing_message["commit"] = {}

        for label, bad_commit in (
            ("missing_message", missing_message),
            ("not_a_dict", "invalid"),
        ):
            with self.subTest(case=label):
                with self.assertRaises(cla.Blocked):
                    cla.evaluate(make_pr(), [bad_commit], [make_comment()])  # type: ignore[list-item]

    def test_rejects_duplicate_commit_sha(self) -> None:
        with self.assertRaises(cla.Blocked):
            cla.evaluate(
                make_pr(commits_count=2),
                [
                    make_commit(sha=HEAD_SHA, author=ALICE, message="First copy"),
                    make_commit(sha=HEAD_SHA, author=ALICE, message="Duplicate SHA"),
                ],
                [make_comment()],
            )

    def test_rejects_missing_author(self) -> None:
        without_author_key = make_commit()
        del without_author_key["author"]

        for label, bad_commit in (
            ("author_none", make_commit(author=None)),
            ("missing_author_key", without_author_key),
        ):
            with self.subTest(case=label):
                with self.assertRaises(cla.Blocked):
                    cla.evaluate(make_pr(), [bad_commit], [make_comment()])

    def test_rejects_co_authored_by_trailer(self) -> None:
        for label, trailer in (
            ("title_case", "Co-authored-by: Bob <bob@example.com>"),
            ("lower_case", "co-authored-by: Carol <carol@example.com>"),
        ):
            with self.subTest(case=label):
                with self.assertRaises(cla.Blocked):
                    cla.evaluate(
                        make_pr(),
                        [make_commit(message=f"Add change\n\n{trailer}")],
                        [make_comment()],
                    )

    def test_rejects_bot_accounts(self) -> None:
        cases = (
            (
                "bot_submitter",
                make_pr(user=BOT),
                [make_commit(author=BOT)],
                [make_comment(user=BOT)],
            ),
            (
                "bot_author",
                make_pr(user=ALICE, commits_count=2),
                [
                    make_commit(sha=PREV_SHA, author=ALICE),
                    make_commit(sha=HEAD_SHA, author=BOT),
                ],
                [
                    make_comment(comment_id=1001, user=ALICE),
                    make_comment(comment_id=1002, user=BOT),
                ],
            ),
            (
                "bot_commenter",
                make_pr(user=ALICE),
                [make_commit(author=ALICE)],
                [make_comment(user=BOT)],
            ),
        )
        for label, pr, commits, comments in cases:
            with self.subTest(case=label):
                with self.assertRaises(cla.Blocked):
                    cla.evaluate(pr, commits, comments)

    def test_rejects_missing_second_author_signature(self) -> None:
        with self.assertRaises(cla.Blocked):
            cla.evaluate(
                make_pr(commits_count=2),
                [
                    make_commit(sha=PREV_SHA, author=ALICE),
                    make_commit(sha=HEAD_SHA, author=BOB),
                ],
                [make_comment(comment_id=1001, user=ALICE)],
            )

    def test_rejects_missing_submitter_signature(self) -> None:
        with self.assertRaises(cla.Blocked):
            cla.evaluate(
                make_pr(user=ALICE, commits_count=1),
                [make_commit(sha=HEAD_SHA, author=BOB)],
                [make_comment(comment_id=1002, user=BOB)],
            )

    def test_rejects_wrong_account_as_sole_signature(self) -> None:
        with self.assertRaises(cla.Blocked):
            cla.evaluate(
                make_pr(),
                [make_commit()],
                [make_comment(user=CAROL)],
            )

    def test_rejects_old_revision_as_sole_signature(self) -> None:
        with self.assertRaises(cla.Blocked):
            cla.evaluate(
                make_pr(),
                [make_commit()],
                [make_comment(body=cla.statement(PR_NUMBER, PREV_SHA))],
            )

    def test_rejects_different_pr_statement_as_sole_signature(self) -> None:
        with self.assertRaises(cla.Blocked):
            cla.evaluate(
                make_pr(),
                [make_commit()],
                [make_comment(body=cla.statement(OTHER_PR_NUMBER, HEAD_SHA))],
            )

    def test_rejects_different_pr_url_as_sole_signature(self) -> None:
        wrong_url = (
            f"https://github.com/{REPO_FULL_NAME}/pull/{OTHER_PR_NUMBER}"
            "#issuecomment-1001"
        )
        with self.assertRaises(cla.Blocked):
            cla.evaluate(
                make_pr(),
                [make_commit()],
                [make_comment(html_url=wrong_url)],
            )

    def test_rejects_edited_comment_as_sole_signature(self) -> None:
        with self.assertRaises(cla.Blocked):
            cla.evaluate(
                make_pr(),
                [make_commit()],
                [make_comment(created_at=TS_CREATED, updated_at=TS_UPDATED)],
            )

    def test_rejects_quoted_comment_as_sole_signature(self) -> None:
        quoted = f"> {cla.statement(PR_NUMBER, HEAD_SHA)}"
        with self.assertRaises(cla.Blocked):
            cla.evaluate(
                make_pr(),
                [make_commit()],
                [make_comment(body=quoted)],
            )

    def test_rejects_truncated_comment_as_sole_signature(self) -> None:
        truncated = cla.statement(PR_NUMBER, HEAD_SHA)[:-12]
        with self.assertRaises(cla.Blocked):
            cla.evaluate(
                make_pr(),
                [make_commit()],
                [make_comment(body=truncated)],
            )

    def test_rejects_checkbox_only_comment_as_sole_signature(self) -> None:
        with self.assertRaises(cla.Blocked):
            cla.evaluate(
                make_pr(),
                [make_commit()],
                [make_comment(body="- [x] I agree to the BytePCM CLA v1.0")],
            )

    def test_rejects_incorrect_digest_as_sole_signature(self) -> None:
        valid = cla.statement(PR_NUMBER, HEAD_SHA)
        bad_digest_body = re.sub(
            r"SHA-256 [0-9a-f]{64}",
            f"SHA-256 {'0' * 64}",
            valid,
            count=1,
        )
        self.assertNotEqual(bad_digest_body, valid)
        with self.assertRaises(cla.Blocked):
            cla.evaluate(
                make_pr(),
                [make_commit()],
                [make_comment(body=bad_digest_body)],
            )


class LiveVerificationTests(unittest.TestCase):
    def setUp(self):
        self.head = make_pr()
        self.head["base"]["sha"] = PREV_SHA
        self.head["base"]["repo"].update({"id": 711, "owner": {"id": cla.OWNER_ID}})
        self.script = [
            self.head,
            {"encoding": "base64", "content": base64.b64encode(cla.agreement()).decode()},
            [make_commit()], [make_comment()], make_comment(), self.head,
        ]

    def verify(self):
        with patch.object(cla, "get", side_effect=self.script):
            return cla.live(PR_NUMBER)

    def test_complete_revision_receipt(self):
        record = self.verify()
        self.assertEqual(record["repository_id"], 711)
        self.assertEqual(record["base"], PREV_SHA)
        self.assertEqual(record["agreement_sha256"], cla.DIGEST)
        self.assertEqual(record["agreement"].encode(), cla.agreement())
        self.assertEqual(record["signatures"][0]["statement"], cla.statement(PR_NUMBER, HEAD_SHA))
        self.assertNotIn("email", record["signatures"][0])

    def test_statement_only_requires_trusted_base(self):
        with patch.object(cla, "get", side_effect=self.script[:2]) as api:
            self.assertEqual(cla.live(PR_NUMBER, True), cla.statement(PR_NUMBER, HEAD_SHA))
            self.assertEqual(api.call_count, 2)

    def test_reject_new_head_during_check(self):
        self.script[-1] = make_pr(head_sha="d" * 40)
        with self.assertRaises(cla.Blocked):
            self.verify()

    def test_reject_edit_during_check(self):
        self.script[-2] = make_comment(updated_at=TS_UPDATED)
        with self.assertRaises(cla.Blocked):
            self.verify()

    def test_reject_changed_base_agreement(self):
        self.script[1]["content"] = base64.b64encode(b"Different terms").decode()
        with self.assertRaises(cla.Blocked):
            self.verify()

    def test_reject_unknown_owner(self):
        self.head["base"]["repo"]["owner"]["id"] = 999
        with self.assertRaises(cla.Blocked):
            self.verify()

    def test_cross_page_commit_lists_require_manual_review(self):
        # A force push between API requests can mix two different histories.
        first = [make_commit(sha=f"{number:040x}") for number in range(100)]
        self.head["commits"] = 101
        self.script[2:3] = [first, [make_commit()]]
        with self.assertRaises(cla.Blocked):
            self.verify()

    def test_one_full_commit_page_has_one_request(self):
        self.head["commits"] = 100
        self.script[2] = [make_commit(sha=f"{n:040x}") for n in range(99)] + [make_commit()]
        with patch.object(cla, "get", side_effect=self.script) as api:
            result = cla.live(PR_NUMBER)
        self.assertEqual(len(result["commits"]), 100)
        self.assertEqual(len([c for c in api.call_args_list if "commits?" in c.args[0]]),1)

    def test_page_limit_and_no_silent_truncation(self):
        with patch.object(cla, "get", side_effect=[list(range(100)), [100]]):
            self.assertEqual(cla.pages("sample", 2), list(range(101)))
        with patch.object(cla, "get", return_value=list(range(100))):
            with self.assertRaises(cla.Blocked):
                cla.pages("sample", 2)


if __name__ == "__main__":
    unittest.main()
