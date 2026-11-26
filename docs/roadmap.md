# Roadmap -- deferred project items

Not blocking. An item enters only with the user's approval; either party can bring one up; an
item leaves picked up into active work or struck by the user.

- **The per-holding record of which meter a holding was taken against, deleted as derivable.** A
  run's applicable meter for a quantity follows from its grant and its place in the tree; grants are
  fixed for life (D48) and an ancestor cannot die before its descendants, so the meter a `take` drew
  from is recomputable rather than stored. That would take a field out of section 7's configuration,
  `take_against` and the LIFO loop in `release` out of the crate, and the paragraph justifying the
  record out of the prose. **It waits because `terminate` removes meters in steps**, so a recomputed
  answer during teardown may differ from the recorded one -- which a green suite would not show.
  Picked up as its own change with its own mutation check, not inside a repair batch.

- The realization layer (docs/spec.md, AGENTS.md, the crates) refactored toward the model; it
  still uses retired words (image, module, flavor), tracked by the model's linter.
- **An earlier single-file draft of the model is kept, outside the published tree, until
  `docs/model/` covers sections 9 to 16.** Its sections 9 to 19 are the only draft of every section
  `docs/model/` has not written -- reaching a limit, grants and admission, the run tree and
  accounting, runs/calls/termination, effect-freedom, the inert set, derived microbes, composition,
  the run record and the correspondences. Dropping it before those are written throws away the
  material they are derived from, and nothing else in it is now load-bearing: the capability
  catalogue, the minimal-core rule, the restriction-language criteria, the requirements and the
  principles have been lifted into `docs/spec.md` sections 1a and 8b.

  One passage is owed a home rather than kept by default: **the draft's provider mechanism** --
  the reservation, the call context as the account, registering a narrowing field as `(name, shape,
  which parameter it constrains)`, and metering a scalar whose meaning the host does not have. It
  is out of the model by ruling, so its destination is the spec, and the design round for `network`
  and `process` is where it earns its place or is dropped.
