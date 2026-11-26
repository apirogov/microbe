# 3. The trust boundary

This section says who is trusted, what trusting them costs, and what the rest of the model must do
to keep the claim below true.

> **The incubator is the trusted computing base.**

## What an incubator is assembled from

An incubator answers capabilities however it chooses (D37), and whatever it answers them *with* is
inside this boundary. Capability code it did not author is the case worth stating, because two
things a microbe gets do not reach it.

- **Confinement does not apply.** Confinement is what a grant does, and such code holds no grant, so
  there is nothing to confine it to.
- **Fidelity is unchecked.** Whether it does what its interface says is true or false, and nothing
  verifies it. Section 8 states what it is obliged to do.

That reaches as far as it does (D5). Code serving a model's token counts or a billing API's units
carries those numbers inward, and taking it into the incubator is trusting them. The model
classifies no value by where it came from, in advance or after the fact: that belongs with the
capability that declares the dimension.

## What the model requires to keep this true

**R1 -- owed by section 7.** Every grant names only installed capabilities, which section 7 proves
as T8. So admission needs no availability check, and a microbe can never reach a capability with
nothing to answer it. What it never guarantees is that an implementation is *able to answer*:
readiness is not a property admission could hold, not being knowable at a point in time without
making the call, and a call that reaches an unready implementation is section 12's.

**R3 -- owed by section 5.** Every capability's refusal channel carries the **whole** refusal
vocabulary section 5 fixes, whether or not a given incubator can produce each token. Without it, a
capability whose answer was replaced would populate a token that was never
reachable before, and a microbe handling the vocabulary exhaustively would have to change -- an
interface change out of something R5 requires to be invisible.

## What the boundary looks like from inside

What a microbe sees is settled elsewhere: a capability is exactly its name and interface version
(R5, section 5), and its grant fixes what it may attempt (section 2). What follows about the
boundary, which nothing else states:

**How a capability is answered can change** with no microbe naming anything different and no grant
rewritten (R5, section 5). The change is a redeployment and not a move the model makes (D44), so it
falls between two incubators rather than between two configurations of one, and no run survives it.
**What survives is grant text the model does not hold**: what an operator writes to admit a root,
and what a spore computes to delegate to a child. That text names a capability by name and version
and nothing about what answers it, so the same text admits the same runs against the new answer --
which is the whole of what stability means here, and why it is a property of the text rather than of
anything a configuration records. This holds of every capability but spawn, whose operations
dispatch to the model's own transitions and which an incubator must therefore answer itself
(section 5).

It preserves the text of a grant, not the review that grant passed: if the new answer declares a
narrowing field the old one did not, existing grants sit at top for it, which R4 reports.

**Availability** is whether a capability has something to answer a call at all -- not whether a
given call succeeds, which is section 12's. A capability is available exactly where it is in the
**installed set** (section 2), and that is the whole of it: the model holds no distinction between
one an incubator answers itself and one it loads code for, which is the incubator's to arrange
(D37).

**And no microbe can reach the gap.** A grant is fixed at admission and names only installed
capabilities (T8, section 7), and the installed set does not move under it, so no call can find
nothing to answer it, and no token names the case. What a microbe cannot learn is
*how* it was answered: no refusal and no answer carries it.

This is what R3 buys: every capability declares every token, so a microbe handling them exhaustively
never has to change when the answer behind a name does. Which of them a given answer can actually
produce is not fixed, and R3 does not claim it is.

## Keeping a confined design reachable

D5 obliges this section to leave room for an incubator that **confines part of itself**: capability
code held to a grant of its own, with bounds and spend accounted for, rather than trusted entire.
That grant is the operator's, given when it deploys the capability and never a caller's along a call
(R8) -- authority does not flow along calls, and a call adds no level to the grant tree. Such a part
is **confined**.

The variant changes what this section says above: code an incubator answers a capability with would
stop being inside the boundary and start being **a node in the grant graph**, whose parent is the
operator and whose grant edge is that deployment.

Reaching it rewrites sections 2 and 3 and changes no microbe's source, manifest or grant. What
changes is which calls succeed, because what a call must clear becomes that part's own accounting.

Three things would stop holding, recorded here so that losing one is a decision rather than a
discovery.

1. **Refusal locality.** `denied` and `exhausted` are verdicts about the caller. They would come to
   depend on state outside the caller's grant, arguments and ancestry: the confined part's own
   balances.
2. **Interference in spend** reaches only unreserved bounds a common ancestor holds -- reserved
   bounds are each run's own (D24). It would extend to bounds the confined part holds, which no
   ancestor of either caller holds and no reservation divides.
3. **A caller is charged what its call spends.** A spend is charged against the caller's own
   balance as it happens (D53). It would stop reaching the caller at all, the confined part
   spending against its own bounds between.

**The graph stays a tree** under either design: a confined part's one grant edge comes from the
operator, and R8 makes a run's call into it a use edge rather than a second parent.
