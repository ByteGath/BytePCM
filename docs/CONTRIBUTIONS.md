# Reviewing a BytePCM contribution

The [CLA](../CLA.md) applies to upstream contributions. Keep code approval separate from the choice to sign. No one may sign for a contributor without legal authority.

## Before approving

1. Work from a trusted checkout of the current upstream `main` branch. Read the author list, commit history, changes and notices. Do not run verification scripts from a proposed branch.
2. Check each contributor's [acceptance](../CONTRIBUTING.md#sign-for-your-contribution) against the exact PR head and the agreement published on the base branch. Run `python -B scripts/cla.py 42` with the PR number. The helper reads public GitHub data without credentials. It cannot post a comment, merge code or certify a person's identity.
3. Verify provenance manually. Git authorship fields can be incomplete or misleading. Look for co-authored changes, imported patches, generated material, third-party code or assets and anyone with employer or client obligations. Confirm the contributor actually controls the rights. Review necessary authorizations privately. Membership in an organization does not establish authority.
4. Resolve any rights gaps before merge. The checker deliberately blocks bots, unlinked authors, co-author trailers, incomplete API responses, PRs with more than 100 commits, oversized comment lists, mismatched identities, edited or stale signatures and changed revisions. Obtain separate dated written grants for any rights the comment cannot establish. For a service failure, retry or manually verify every item. A failed check never counts as assent.
5. Review the code and run relevant tests. Once the revision is final, use `python -B scripts/cla.py 42 --record` to keep a local record of the verified agreement, public signature comments and commit IDs in `.local/cla-receipts/`. Back up these records privately, together with any separate signed authorizations. Never put them in a release. If manual evidence is necessary, retain the equivalent evidence and the reason for manual review.
6. Immediately before approving and merging, match the PR head to the checked head, confirm each original comment is still present with no edited indicator, inspect the timeline for force pushes and review changes to the base agreement. GitHub timestamps can miss edits within the same second. If a previous head was restored, get fresh signatures after the last push and retain their exact comment links. A new head requires new signatures and a fresh record. Retain the final merge ID with the record, especially after a squash. Never use an administrative bypass to accept an unsigned outside contribution.

## Limits

The helper compares account IDs, text and timestamps returned by GitHub. It cannot establish legal identity, check an employer's policy, detect undisclosed authors, guarantee that an account is secure or provide an immutable signing service. An account holder's assertion is evidence for a human reviewer. If authority remains unclear, leave the contribution unmerged and seek advice.

The code owner reviews changes to the agreement, verification helper and ownership rules too. When changing the terms, give them a new version and digest. Preserve previous versions in Git and keep any corresponding signature records. Previously granted rights remain subject to the agreement that was signed.

A separate commercial license can cover only rights the Steward actually holds. Before promising different terms, check every included contribution, pre-existing component and dependency. No rights in a user's recordings or in unrelated works are granted by the CLA.
