# Assurance case

**Claim.** A released Tarn meets its security requirements: web content, imported data, filter
lists, themes, extensions, AI output, update feeds and local programs cannot reach past the
boundaries `threat-model.md` sets, on any of the five clients.

The argument below rests on three things: the threat model names every trust boundary, the design
follows a small set of principles at each one, and the evidence shows the mitigations hold. The S
numbers are rows of `threat-model.md`, whose Status column records what the code enforces today;
the actors and interfaces are in `architecture.md`, the algorithms in `cryptography.md`.

## 1. Every boundary is known

`architecture.md` lists every actor and every interface the released apps offer to the outside,
and `threat-model.md` gives each boundary its threats and mitigations:

| Boundary | Rows |
|---|---|
| Web content → shell | S1, S5, S6, S10, S14, S23, S24, S25 |
| Page text → AI model; AI model → CLI helper | S2, S3, S17 |
| Extensions and themes → pages and shell | S18, S28, S29 |
| Other browsers' profiles → import; cookie bridge | S26, S27 |
| Filter lists → rule compiler | S20 |
| Update source → app; release pipeline | S4, S13 |
| Other apps and local programs → shell | S6, S22, S31 |
| Network and engine: TLS, fingerprinting, engine updates | S7, S15, S16 |
| Downloads → disk | S11 |
| Disk; profiles; shell compromise | S8, S9, S12, S21 |
| Sync storage → app | S19 |
| Planted instructions → contributors' AI agents | S30 |

A pull request that touches a boundary names its row and says how the mitigation still holds
(`AGENTS.md`, guideline 6).

## 2. The design follows secure design principles

- **Least privilege.** Pages get no bridge into the shell (S1); the AI model has no tools in any
  provider (S2); extensions get only the sites the user grants (S18); `unsafe` is allowed in two
  crates only (S21).
- **Fail-safe defaults.** A certificate error stops the load (S7); a filter bundle or update with a
  bad signature is refused and the last good one kept (S4, S20); a feature that could reveal
  something about the user is off until they turn it on (`AGENTS.md`, rule 9).
- **Complete mediation.** One navigation policy (`nav_policy`) judges every typed URL, link, frame,
  redirect hop, pop-up and download on every client (S6, S10, S25).
- **Economy of mechanism.** State and policy are written once in the shared crates and every
  client calls them (`shared-core.md`), so a protection cannot differ between clients.
- **Separation of privilege.** Release and filter-list signing keys live only in protected CI
  environments, apart from build jobs (S4, S20); changes to protected paths need a Code Owner (S30).
- **Psychological acceptability.** The origin is always visible and punycode exposes look-alike
  names (S5); every state a user can enter has a visible way out.

## 3. Common weaknesses are countered

| CWE | Weakness | Rows |
|---|---|---|
| CWE-77, CWE-78 | Command injection through the AI CLI | S17 |
| CWE-94, CWE-829 | Code from an untrusted source: page scripts, themes, dependencies | S1, S13, S24, S29 |
| CWE-119, CWE-787 | Memory-safety errors | S21 (Rust, `forbid(unsafe_code)` outside FFI) |
| CWE-200, CWE-359 | Exposure of private data across sites or profiles | S3, S8, S9, S26 |
| CWE-22 | Path traversal in downloads | S11 |
| CWE-295 | Improper certificate validation | S7 |
| CWE-345, CWE-347 | Unverified updates, filter lists or catalogs | S4, S20 |
| CWE-346, CWE-918 | Public pages reaching localhost or the LAN | S10 |
| CWE-400 | Resource exhaustion by pages, lists or themes | S14, S20, S23, S29 |
| CWE-451, CWE-1021 | Spoofed or hidden security UI | S5, S29 |
| CWE-20 | Unvalidated input from imports, bundles and agent requests | S27, S20, S31 |

## 4. Evidence

- **Tests.** The protections have integration tests in `crates/app/tests` (`blocking`, `egress`,
  `lockdown`, `redirects`, `referrer`, `tls_policy`); policy is unit-tested in the shared crates,
  and CI measures line coverage of them with `cargo llvm-cov`.
- **Fuzzing.** Parsers of untrusted input have targets in `fuzz/fuzz_targets` (`fuzz.yml`), and a
  tagged release is fuzzed before it is signed (`release.yml`).
- **Static checks.** `clippy -D warnings`, `cargo deny` (advisories, licences, sources), the
  `undocumented_unsafe_blocks` lint, CodeQL (not of the vendored Rune and GPUI),
  `zizmor` for the workflows, and OpenSSF Scorecard.
- **Review.** Every change needs a maintainer's approval and DCO sign-off; protected paths need a
  Code Owner.
- **Supply chain.** Pinned dependencies and actions, SBOMs, and attestations with SLSA provenance
  for every release file (`../SECURITY.md`, "Verifying a release").

## 5. What it does not cover

The risks this design cannot close, such as an unpatched engine zero-day or malware already running
as the user, are listed in `threat-model.md`, "Risks that remain".
