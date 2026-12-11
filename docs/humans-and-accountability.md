# Humans and accountability

Status: proposal. Nothing here is implemented yet, except where "Today" says so.

Niyam treats humans as special. Every action traces back to someone who can answer for it. Some
actions need a human to be present when they run, and agents are always distinguishable from
humans. This document explains why, describes the model, and sketches the API.

## Why: how responsibility works in law

This section is a general summary to guide the design. It is not legal advice, and the details vary
by country.

Two systems assign responsibility, and they ask different questions.

- **Criminal law asks who is punished.** It needs both an act and a culpable state of mind
  (intent, recklessness or gross negligence), and it judges each person on their own conduct and
  knowledge. Turkey's criminal code says this directly for negligence by several people (TCK 22/5):
  each person answers for their own fault, and courts commission expert reports that apportion fault
  between the parties. Companies can be prosecuted in the US. In the UK they can be prosecuted under
  the Corporate Manslaughter Act 2007, which looks at how senior management organised the work. They
  cannot be prosecuted in Turkey or Germany, where companies face fines and measures such as licence
  revocation instead.
- **Civil law asks who pays.** An employer is liable for harm its employees cause in the course of
  their work (in Turkey, TBK 66). Product liability is strict: the maker pays for a defect whoever
  caused it. The EU's revised Product Liability Directive (2024/2853) covers software and AI, and it
  lets courts presume a defect when a system is too complex for the victim to prove one.

Three consequences shape the design:

1. **Software is never the responsible party.** An AI agent has no legal personhood; the law treats
   it as a tool used by whoever deployed it. Courts have already held companies to what their
   chatbots said (Moffatt v. Air Canada, 2024).
2. **When harm builds up over years of decisions, records decide the outcome.** This is the "problem
   of many hands". Organisations carry strict and regulatory liability. Individuals are prosecuted
   only where someone can show that a specific person knew of a specific risk and went ahead anyway.
   Investigators rebuild that from design records, reviews, tickets and approvals. _Who knew what,
   and who approved what_ is the question niyam's records must answer.
3. **A nominal human in the loop can end up taking the blame.** After Uber's self-driving test car
   killed a pedestrian in 2018, the backup driver was prosecuted and Uber was not. Researchers call
   this a _moral crumple zone_. "Every agent is backed by a human" must not mean "a human signs off
   on things they cannot judge".

Regulated industries already name the people accountable for specific duties:

- the EU medical device regulation (MDR) requires a person responsible for regulatory compliance;
- the UK Senior Managers Regime requires named senior managers;
- the EU AI Act requires deployers to assign human oversight to competent people (Art. 26);
- FDA electronic-signature rules require each signature to record its _meaning_ (21 CFR 11.50).

Niyam should make these patterns easy to model.

## Two questions, kept apart

| Question       | Answered by              | Example                                             |
| -------------- | ------------------------ | --------------------------------------------------- |
| Attribution    | the **chain**            | jc → grant g1 → agent `release-bot` → as org `acme` |
| Accountability | the **answerable party** | org `acme`, with steward jc for `release-bot`       |

Attribution is about cause: everything that led to this action. Accountability is about who
answers for it. They often differ. An agent may act on its own schedule, without any human starting
the action, while a named human still answers for the agent.

## Actors

An actor is **human** or **non-human**. This is fixed by its definition.

```ts
export const User = defineActor("supernova.user", { human: true, id: r.string() });

export const Agent = defineActor("supernova.agent", {
  human: false,
  id: r.string(),
  // proposed: who may answer for an agent
  accountable: [User, Organization],
});
```

**Today:** `defineActor` takes `human`, and `perform` rejects a principal whose `via`/`actor` chain
contains no human actor (`NotPermittedError: action cannot be traced back to a human`). That check
cannot represent an agent acting on its own schedule, and it does not tell a human who is present
apart from a human merely named in the chain. The rest of this document replaces it.

### Answerable party and steward

Every non-human actor has an **answerable party**, which is a human or an organisation. This is a
relation, so it is versioned, released and locked like the others:

```ts
export const AgentAnswerable = defineRelation("supernova.agent.answerable", {
  from: Agent,
  to: r.ref(User, Organization),
}).version(1, r.object({}), { since: Release.Spring });
```

When the answerable party is an organisation, the agent must also have a **steward**. The steward
is a human member of that organisation who can approve, review and revoke what the agent does.
Organisations only act through people, so a human has to be able to act on warnings.

```ts
export const AgentSteward = defineRelation("supernova.agent.steward", {
  from: Agent,
  to: User,
}).version(1, r.object({}), { since: Release.Spring });
```

The platform resolves both **when an action runs** and stores them on the action's record, so
later changes of role or ownership do not rewrite history.

Rules:

- A non-human actor without an answerable party cannot act.
- An organisation-answerable agent without a steward who is a current member of that organisation
  cannot act.
- Changing the answerable party or the steward is itself an action, attributed and approvable like
  any other.

## The chain

A principal becomes a chain of links. Each link records how one actor came to act for, or as, the
next one:

```ts
type Link =
  | { kind: "authenticated"; actor: ActorRef; credential: CredentialRef; presence: Presence }
  | { kind: "delegated"; actor: ActorRef; grant: GrantRef } // agent acting under a grant
  | { kind: "acting-as"; actor: ActorRef; relation: RelationRef }; // user acting as org, via membership

type Presence = "verified" | "session" | "none";
```

- **Presence** comes from how the credential was used. For example, `verified` means a passkey
  with user verification, signalled by the token's `amr` claim; `session` means an ordinary
  logged-in session; `none` means an API key or a service token. An API key belonging to a human
  is not that human.
- **Grants** are entities. A grant records who issued it (always a human), to which agent, which
  actions it covers (by name and version range), its limits, and when it expires. Revoking a grant
  stops every chain that passes through it.
- The platform validates every link when the action runs: the credential, the grant, and the
  membership edge for `acting-as`.

The context exposes the chain directly, plus helpers for the common questions:

```ts
ctx.chain; // Link[]
ctx.actor; // last link: who the action is performed as
ctx.human; // the present human, if any (presence: verified | session)
ctx.answerable; // { party, steward? } resolved for this action
```

## What actions require

An action declares how much human involvement it needs. The requirement is part of the action's
version, so it is released and locked with it.

```ts
export const refund = defineAction("store.refund", { human: "present" }).version(1, {...});
export const syncPrices = defineAction("store.prices.sync", { human: "answerable" }).version(1, {...});
```

| Requirement              | Passes when                                                     |
| ------------------------ | --------------------------------------------------------------- |
| `"answerable"` (default) | the chain resolves to an answerable party                       |
| `"present"`              | a human with presence `session` or `verified` started the chain |
| `"verified"`             | a human with presence `verified` started the chain              |
| `{ approvals: … }`       | enough approvals, see below, plus any of the above              |

Raising a requirement in a new version is always allowed. Lowering one is a change to a rule, so
it needs approval (see "Rules are attributed too").

## Approvals

An approval is evidence of what a human knew. It records:

```ts
interface Approval {
  approver: ActorRef; // a human, with presence verified
  meaning: "reviewed" | "approved" | "accepts-responsibility";
  subject: {
    action: string;
    version: number; // the action version that was approved
    input: unknown; // the exact input, in that version
    digest: string; // canonical JSON hash of the above
  };
  requirement: { rule: string; version: number }; // the rule that asked for approval
  shown: string; // digest of what the approver was shown
  at: Date;
  viewedFor: number; // ms between opening the request and deciding
}
```

- **Approvals keep the requirement they were collected under.** If the rule later becomes 3-of-5,
  a request already approved under 2-of-3 is judged by the old rule, and the record shows which
  rule that was.
- **Input changes invalidate approvals.** The subject digest must match the input that finally runs.
- **No self-approval.** The initiator, its answerable party and its steward cannot approve their
  own request. Further separation of duties is configurable.
- **M-of-N** is declared as a policy over a relation, e.g. "2 of the org's owners".

### Avoiding moral crumple zones

Approvals should be meaningful, not a formality. The platform cannot judge that, but it can record
enough to show it later and warn about obvious cases:

- `viewedFor` and whether the details were opened, so approvals given in under a second stand out;
- what was shown, so it is clear whether the approver could have seen the problem;
- an option to route approvals only to holders of a given role, rather than to anyone available.

The record shows both the human's share of the decision and the system's.

## Rules are attributed too

In the many-hands case, the change that causes harm is often a change to a rule or to an action
made long before. So changes to the definitions are attributed as well:

- Each released version of an action, event, relation or rule, and each change to a requirement,
  records who proposed it and who approved it.
- The lock file already freezes _what_ each released version is and _when_ it shipped (`since`).
  It gains a reference to the approval record for each version.
- Every action record names the exact rule versions it ran under, so "which rules allowed this, and
  who approved them" can be answered for any past action.

## What an action record holds

```ts
interface ActionRecord {
  id: string;
  action: { name: string; version: number };
  input: unknown; // canonical, in the version performed
  chain: Link[];
  answerable: { party: ActorRef; steward?: ActorRef };
  rules: { name: string; version: number }[];
  approvals: Approval[];
  outcome: "succeeded" | "failed" | "rejected";
  events: string[]; // ids of events emitted
  at: Date;
}
```

Records are append-only, and each one is chained to the one before it with a hash, so tampering is
detectable. Deleting a record for privacy reasons (for example, a KVKK erasure request) replaces the
personal data with a tombstone and keeps the chain intact.

## In Supernova

- `accounts.organization.member.add` v3: requires `"present"`. Adding an owner requires
  `{ approvals: 1 of owners }`.
- A `supernova.agent` actor for release bots. Organisations own them, with a steward from the
  organisation's admins. Grants cover `news.post.publish` v2 and nothing else.
- `store.purchase`: `"present"`. An agent can never buy on someone's behalf without the human there.

## Open questions

- **Agents that start other agents.** Should a grant allow re-delegation, and how deep can that go?
  The proposal is no re-delegation by default, with an explicit depth limit when it is allowed.
- **Stewards who leave.** When a steward leaves the organisation, the agent stops. Should an owner
  be able to take over automatically, or should it always be an explicit action?
- **Offline approvals.** Long-running processes (sagas) span many actions. Does one approval cover
  the whole process, or only its first step?
- **Who reads the records.** Should audit records live in their own service, with its own access
  rules, separate from the services that write them?
