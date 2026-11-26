# microbe-core

The authority rules behind [microbe](https://crates.io/crates/microbe): the shapes a grant can
take, how grants narrow, the refusals, and the state machine they drive. It has no dependencies,
so its invariants are property-tested directly.

This is an internal part of `microbe`, whose runtime enforces these rules. Depend on `microbe`
instead; its [README](https://github.com/apirogov/microbe#readme) shows how to use it.
