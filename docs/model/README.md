# The microbe model

What the system *is*, independent of how it is built. Nothing here should need changing if the
runtime, the language or the wire format changed. `docs/spec.md` is the realization and may name
libraries; this model may not.

One file per section. Each says what belongs to it and defers the rest. The user's standing rulings
are in `DECISIONS.md` -- the source the sections are derived from and the authority over them. This
file is the outline: one row per section with its state, and it hosts the registers.

## Sections

|                                 | file                                                   | state       |
| ------------------------------- | ------------------------------------------------------ | ----------- |
| **I -- Frame**                  |                                                        |             |
| 1                               | [Thesis](01-thesis.md)                                 | drafted     |
| 2                               | [Vocabulary and notation](02-vocabulary.md)            | drafted     |
| 3                               | [The trust boundary](03-trust-boundary.md)             | drafted     |
| **II -- The algebra**           |                                                        |             |
| 4                               | [Shapes and narrowing](04-shapes.md)                   | drafted     |
| 5                               | [Capabilities](05-capabilities.md)                     | drafted     |
| 6                               | [Quantities: kinds and composition](06-quantities.md)  | drafted     |
| **III -- The formal incubator** |                                                        |             |
| 7                               | [The state model, axioms and theorems](07-state.md)    | drafted     |
| 8                               | [Obligations and named assumptions](08-obligations.md) | drafted     |
| **IV -- Mechanism**             |                                                        |             |
| 9                               | Admission                                              | not written |
| 10                              | The grant graph: delegation, charging and metering     | not written |
| 11                              | Lifecycle: instances, calls, concurrency, termination  | not written |
| 12                              | Reaching a limit                                       | not written |
| **V -- Consequences**           |                                                        |             |
| 13                              | Effect-freedom, determinism and the inert set          | not written |
| 14                              | Identity and derived microbes                          | not written |
| 15                              | Composition                                            | not written |
| 16                              | The run record                                         | not written |
| **Appendix**                    |                                                        |             |
| A                               | Prior art and correspondences                          | not written |

The **requirements register** below is this document's list of requirements; no section restates it.
**Out of scope** is section 1's, in full. **Prior art** is an appendix rather than a section,
because the sections name established concepts where they arise rather than collecting them.

**Reading order is numeric.** Where a section must use a word a later one owns, it glosses the word
in place and defers the laws. **Writing order is not:** 3, 2, 4, 6, 5, then 7 and 8, then IV, then V
-- the algebra before the sets that instantiate it, and the sets before the mechanisms that use
them.

## Requirements register

Constraints one part of the document places on another, mostly section on section. Each is stated
and argued where it arises, and listed here so the section that must honour it can be checked
against something written down. **From** is where it is stated; **on** is the section that owes it,
which may be unwritten -- an unpaid debt is the normal state of a row, not a defect. Where a section
introduces one it does so as *Rn -- owed by section k*, which names the debtor and is not a
citation; the rest are stated in prose.

|     | from | on     | requirement                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             |
| --- | ---- | ------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| R1  | 3    | 7      | Every grant names only installed capabilities, the installed set not moving while an incubator runs; a microbe can therefore never reach a capability with nothing to answer it, and no admission check for one is needed. Presence, never the ability to answer.                                                                                                                                                                                                                                                                                                                                                                                       |
| R3  | 3    | 5      | Every capability's refusal channel carries the whole vocabulary section 5 fixes, whether or not a given implementation can produce each token.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          |
| R4  | 4    | 5      | The incubator reports a newly added narrowing field or spend dimension when the operator deploys the capability: that the operator's own grant leaves it at top where it is silent, that grant text written before it does the same, and whether it widens authority or only unmeters a cost.                                                                                                                                                                                                                                                                                                                                                           |
| R5  | D6   | 5      | A microbe's view of a capability is its name and interface version, and must be stable across implementation change. Section 3 depends on that view and does not establish it.                                                                                                                                                                                                                                                                                                                                                                                                                                                                          |
| R6  | 4    | 5      | `permits(restriction, call)` is the conjunction over the capability's fields of `demand(call, f) <= restriction(f)`, in that field's own shape order, a demand being what one call needs and read off it by the capability's own code (section 2): no cross-field logic, no negation, no predicate of the capability's devising. Monotonicity is then a consequence, not an obligation. It discharges the clause about which operations are permitted; the clause about amounts spendable is the scalar order itself wherever a bound is concerned; that an implementation returns no more under a narrower field is section 8's.                       |
| R7  | 4    | 9      | The consequences of absence -- a `requires` name absent is rejected, an `optional` name absent is simply not granted (Q1 asks whether admission must say so), and a granted *capability* name the manifest never declared is refused, as is a bound on a capability the grant does not name (D18) -- become admission conditions.                                                                                                                                                                                                                                                                                                                       |
| R8  | 3    | 10, 11 | A call into a confined part of an incubator is a use edge and never a grant edge, and its grant is the operator's act at deployment, never a run's: authority does not flow along calls, a call adds no level to the grant tree, and no node gains a second parent.                                                                                                                                                                                                                                                                                                                                                                                     |
| R11 | 1    | 7, 8   | That no channel beside the one A1 declares carries an effect. Section 1's containment claim rests on it and section 2's `Microbe` entry defers to it, and neither can establish it; a realization must supply it, and section 8 records it as O1. The channels section 1 excludes -- balances shared under a common ancestor, and timing -- carry information and no effect, so they are outside this and stay outside.                                                                                                                                                                                                                                 |
| R12 | 3, 7 | 8      | What capability code an incubator did not author is obliged to do, judged by the operator at install and verified by nothing: that it does what its interface says and demands of a call what that call will do, that it returns no more under a narrower field than under a wider one, and that it confers the use of a credential and never the credential itself. Section 7 states the first two as A3; section 8 records all three, as O2, O3 and O5. That an incubator meters faithfully with the numbers such code reports (D5) is the incubator's own and is section 8's O4, judged by whoever deploys it rather than by an operator at install. |
| R13 | 2    | 5, 7   | That a run handle reaches only the parent that spawned its target (G10), so it confers nothing and needs no unforgeability.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             |

## Open questions

Raised somewhere, owed by the section named. These are gaps in what is not yet written, not gaps in
what is.

|     | owed by | question                                                                                                                                                                                                                                 |
| --- | ------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Q1  | 9       | Whether admission must tell a spore which of its `optional` names it was granted. A spore that changes what it does when one is absent needs to know; one that only uses what is present does not.                                       |
| Q2  | 14      | Whether the model has any handle beside a run handle, and if so whether it is transferable. D31 settles run handles -- non-transferable -- and nothing yet issues another kind; section 14 needs the answer for a spore named by digest. |

## Review plan

Which cross-scope reviews are owed. A cross-scope review is due for an edge when either endpoint
changed since this plan last marked it reviewed, so the plan rather than memory is what says whether
one is owed. It starts with every edge unreviewed: nothing in the corpus records otherwise, and an
edge assumed reviewed is one nobody will look at again.

Only written sections appear. An edge whose other endpoint is unwritten is owed by the register row
that names it, not by this table.

|     | edge | due because                                                     | reviewed |
| --- | ---- | --------------------------------------------------------------- | -------- |
| E1  | 1-2  | adjacency                                                       | --       |
| E2  | 1-3  | the containment claim rests on who is trusted                   | --       |
| E3  | 1-7  | R11                                                             | --       |
| E4  | 2-3  | adjacency; *incubator*, *host*, *operator*                      | --       |
| E5  | 2-4  | *grant*, *restriction*, *shape*                                 | --       |
| E6  | 2-5  | R13                                                             | --       |
| E7  | 2-6  | *bound*, *quantity*, *meter*                                    | --       |
| E8  | 2-7  | R12, R13; *run*, *handle*, *refusal*                            | --       |
| E9  | 3-4  | adjacency                                                       | --       |
| E10 | 3-5  | R3                                                              | --       |
| E11 | 3-7  | R1, R12                                                         | --       |
| E12 | 4-5  | R4, R6; adjacency                                               | --       |
| E13 | 4-6  | a bound is an amount, ordered by section 4                      | --       |
| E14 | 4-7  | admission applies the algebra                                   | --       |
| E15 | 5-6  | adjacency; a spend dimension is a quantity                      | --       |
| E16 | 5-7  | the guards refuse in section 5's vocabulary; spawn's operations | --       |
| E17 | 6-7  | adjacency; meters, kinds, reservability                         | --       |

The crate is not a section and has no outline row, so its pairings are not edges. They are
tracked here because the same question applies to them -- which are owed -- and a pairing is due
when either the module or the section it realizes changed.

**`microbe-core` is product code and the only copy of these rules**: `microbe` decides every
capability check there and runs every tree there. That does not change the pairing question, which
is still whether the module does what the section says; it changes what a divergence costs, since
what the two disagree about is a defect in something that runs. A pairing is therefore owed when
the product's use of the crate changes its API as well as when either side's rules move.

|     | pairing                                       | section | reviewed |
| --- | --------------------------------------------- | ------- | -------- |
| M1  | `grant.rs`, `shape.rs` (`microbe-core`)      | 4       | --       |
| M2  | `config.rs`, `theorem.rs` (`microbe-core`)   | 7       | --       |
| M3  | `transition.rs` -- `admit` (`microbe-core`)  | 7       | --       |
| M4  | `transition.rs` -- the rest (`microbe-core`) | 7       | --       |
| M5  | `token.rs`, `quantity.rs` (`microbe-core`)   | 5, 6    | --       |

`microbe` (its runtime half) is the realization, and non-negotiable 6 makes it a review endpoint
on the same terms: a code unit's question is how it stands to the prose it serves, no more and no
less. Its prose is `docs/spec.md` rather than a model section, and for the units that decide
authority it is both -- the host decides every capability check in `microbe-core`, so what those
units are held to is the model, through the crate.

Ordering is by what a finding costs and by what moves code. H1 to H6 come first because they
carry the containment claim; the structure round comes after them because their repairs may move
structure; the prose round comes last, over a tree that has stopped moving. **Duplication,
hardcoding and architecture are one round and not three** -- section 8a's table was all three at
once, and splitting them guarantees the later one reopens what the earlier closed.

|     | unit                                                  | prose it serves | reviewed |
| --- | ----------------------------------------------------- | --------------- | -------- |
| H1  | `policy.rs`, `capability.rs`                          | 8a; model 4, 5  | --       |
| H2  | `caps.rs` -- gating and wiring, by block              | 8b; model 5     | --       |
| H3  | `process.rs` -- `prepare_with` and `linker`          | 8; model 5      | --       |
| H4  | `spawn.rs`, `tree.rs`                                 | 15; model 7     | --       |
| H5  | A1, A3 and T5: what would establish them, per capability | 1a; model 3, 8 | --    |
| H6  | D31's second clause, and what else leaks the same way | model 7         | --       |
| H7  | structure: duplication, hardcoding, architecture      | 5, 8a, 8b       | --       |
| H8  | prose: `spec.md` and `cli.md` against the tree        | --              | --       |

H5 is not a divergence question and returns a list rather than findings. `microbe-core` states
that A1 and A3 are unverifiable where it sits and leaves them to a realization; `containment.rs`
establishes containment for `fs` and nothing establishes it for anything else, so what is owed is
the enumeration -- per capability, what a test would have to show -- before any test is written.

H6 is already known to be enforced nowhere. The round's question is not whether
it holds but what closing it costs, and whether the same gap admits anything else.

**A code round reads `microbe-core`**, which a prose round never may. The rule on
`review-prompt.md`'s `$do_not_open` binds prose rounds, where the crate agreeing with the text
would launder one author's reading into a second opinion. Here the crate is the rule the unit
under review has to obey, so for H1 to H6 it is required reading and not a contaminant.
