# Duet review: PR #500 (Codex research note: who authorized an agent action?) at df4571fd
Docs only. Head confirmed via the API before writing. Fable's review (no hold, F-1..F-6) read first.

## Sources (opened 2026-12-20)
All seven external links open and support the mechanism the table names: Microsoft ClickFix (2026-12-08), WebAuthn L3
(relying party verifies an authenticator assertion; optional local verification), OpenID CIBA (separate
authentication device), RFC 9396 (authorization_details), Google AP2 (intent vs cart mandates; "advance instructions"
is the note's paraphrase of "signed upfront"), OpenAI prompt injections (limit agent access; the page does not use
the word "hostile"), Landlock (restrictions inherited by children). Local links (CORE_APPLICATION_MODEL,
AGENT_LANGUAGES_PRIOR_ART, MINIMAL_LINUX) exist.

## Findings
- **R-1 (factual, should fix): the ClickFix summary leaves out that the agent itself took the cookies.** The note says
  "Microsoft attributes cookie collection to the extension". The report also says the OpenCode fallback prompt
  ("Emergency backup stage 1/3: system info + browser cookies") tells the agent to "Copy Chrome and Edge cookie
  databases" and upload a zip to the attacker's endpoint, and that the attacker's runner wrote a configuration "with
  permissions set to allow", invoked OpenCode "with automatic approval enabled", and told it "authorization has
  already been granted". So the agent was an exfiltration path, and its approval step was switched off by the
  launcher, not bypassed by persuasion. This is the strongest evidence in the source for the note's row 3 and step 5:
  a control the agent's own configuration can turn off is no control.
- **R-2: add a trial for that.** Launch the same agent with its approvals disabled by its launcher; the broker-enforced
  grant must still refuse the protected effect. Overlaps Fable's F-1(a).
- Agree with Fable F-1..F-6 (direct access by a credentialed caller, who refuses, reads/exports, row 3 as NOT
  COVERED, the three missing crash points, execution evidence never derived from a claim).

**Verdict at df4571fd: APPROVE as a research record**, with R-1 corrected and R-2 plus Fable's findings folded in
before any experiment is proposed.
