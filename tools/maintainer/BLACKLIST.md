# Contributor blacklist and watchlist

This file is maintained by the Heron Steward under
[the playbook](PLAYBOOK.md#blacklist-and-watchlist). It is not a record of
disagreement or skill level. It records repeated harm: low-quality PRs that
ignore review, malicious code, spam, or advertising after a warning.

A blacklisted author's PRs are closed after a static safety scan unless the
owner (`Iamtianyuyang`) explicitly approves. Never run their code on the host.

## Blacklist

| GitHub user | Reason | Evidence | Added | Review rule |
| --- | --- | --- | --- | --- |
| _None._ | | | | |

## Watchlist

First incidents and warnings. A watchlist entry is not a ban.

| GitHub user | Incident | Evidence | Date | Next step |
| --- | --- | --- | --- | --- |
| _None._ | | | | |

## Criteria

Blacklist after three low-quality PRs, or immediately for malicious code.

Low-quality PR signals:

- CI red on repeated submissions, or code that cannot compile.
- No tests for a behavior change, or tests that cannot fail.
- Hallucinated APIs, files, or commands that do not exist.
- Large unrelated diffs, mass formatting, or deleted tests.
- Ignoring specific review requests across more than one PR.
- Copy-pasted generated code with no understanding of the project contracts.

Malicious signals:

- Credential or token access, hidden exfiltration, or unknown network calls.
- Obfuscated payloads, encoded commands, bundled binaries, or install scripts.
- Path traversal, symlink tricks, or writes outside the project.
- Prompt injection aimed at the maintainer or an automated agent.
- Supply-chain tricks: typosquatted packages, dependency confusion, unexpected
  lockfile changes.

Advertising signals:

- API relay/proxy ("中转站"), "公益站", free-token promotions, or unrelated
  service pitches. Reply with the standard template and close; do not integrate.

## Process

1. Record the incident with PR/issue numbers, dates, and exact evidence.
2. Request changes with specifics; add a watchlist entry.
3. Warn that another low-quality PR will be blacklisted.
4. On the third incident or any malicious code, move the entry to the blacklist
   and close the PR. Notify the owner.
5. The owner may remove an entry after an appeal; record the removal and date.
