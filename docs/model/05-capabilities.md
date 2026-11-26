# 5. Capabilities

What a capability is to a microbe, the one capability the model defines itself, and the refusal
vocabulary every capability answers in. **The model names no further set.** Which capabilities an
incubator answers is a deployment's business (D44), and a spore that cannot run without one says so
in its manifest, which admission enforces -- so nothing is bought by a list of capabilities the
model blesses.

## Capability identity (R5, D6)

A microbe's view of a capability is its **name and interface version**, and nothing else -- not the
implementer, not how the incubator answers it, not which build, not what an implementation spends
internally. A manifest identifies a capability by `capability@version` and by nothing about its
implementation.

For that to hold without manifests churning, a version pins less than the whole capability:

- a **version pins the operation surface** -- what a guest may call, and with what types -- and, for
  a field the version already names, that field's universe including its top, so that swapping an
  implementation cannot widen a grant silent on that field. A field the version does not name is the
  third bullet's;
- a **version does not pin a spend dimension's name**, which is the capability's (section 6);
- **narrowing fields and spend dimensions may be added** without a version bump; section 4 fixes
  what that means for grants written before them, and R4 is what it costs;
- **removing** a narrowing field or a spend dimension *is* a bump, since removal widens what is
  reachable or silently unbounds a cost. Removing an **operation** is a bump by the first bullet,
  which pins the surface; it narrows what is reachable rather than widening it.

A manifest names exactly one version per capability and no range, and **comparison is exact**:
breadth comes from versions churning rarely, not from compatibility reasoning the incubator would
have to perform.

## The spawn capability

**Creating a run is an effect outside the caller**, so spawning is a capability and a microbe not
granted it cannot delegate at all. It is opt-in twice and refusable like any other.

Its **operation surface** is four (D30), which a version pins as it pins any other:

| operation | does                                       | returns        |
| --------- | ------------------------------------------ | -------------- |
| `open`    | spawn a run and keep it live               | a handle to it |
| `start`   | hand a live one arguments, return at once  | --             |
| `join`    | wait for started work and take its result  | its result     |
| `close`   | end it, wherever it is                     | --             |

**The surface is these four and no fifth.** `start` then `join` is the synchronous form, sugar at a
realization's API rather than an operation of its own; one-shot is the whole sequence fused (D7); a
session is the same handle with more work put through it.

The pair exists so that a parent is not always blocked on its child. A parent **blocked in `join`**
is making no calls and could `close` nothing, so a child that will not stop could be reached by
nobody but the incubator on a deadline. A parent that started its child holds its handle and is
free.

Only the run that spawned
the target may use its handle (G10, section 7), so the handle needs no unforgeability to be safe:
one naming a run its bearer did not spawn is `denied`, whoever holds it. Section 7 is where that
discharges R13.

It declares the two dimensions its calls move: **runs spawned**, a budget cumulative over the
subtree, charged at `open`; and **live runs**, a ceiling on how many exist at once, held from `open`
until the run ends. A run that does not hold the capability cannot spawn. A bound on either
dimension is **refused** where the grant does not name spawn, as is a grant handing spawn to a
spore whose manifest never declared it (D18, section 4; what carries no declaration at all is no
spore, D58), so nothing is ever reserved against a
parent for a spawn that can never happen. An operator wanting a cap on runs across every root it
requests states that bound in its own grant (section 2), which every root run then draws on.

It narrows along **which spores a run may bring into being** (D56): a name set, whose universe is
the set a launch offered. What the offered set bounds is what *exists* to be spawned, and it is the
same for every run in the tree; this bounds which of them a given run may name, which nothing
else says. Unstated is top, so a grant naming spawn and no field may name anything it was
offered.

**An incubator answers spawn itself, and it is the one capability it cannot answer any other way.**
Section 3 lets how a capability is answered change with no grant rewritten; spawn is excepted,
because its four operations dispatch to transitions of section 7's own -- `open` to admission,
`start` and `join` to the transitions of those names, `close` to termination -- and those are the
model's, not an implementation's.

`runs spawned` is cumulative over a subtree, so a chain of depth *k* costs *k* spawns; and a parent
outlives its children -- a run's end ends its whole subtree -- so every level of a chain is live at
once and `live runs` bounds depth too. Both bound depth only where a bound was written; where no
ancestor states either -- D8's normal case -- nothing bounds the tree, and an operator that wants
one bounds itself (section 2, D27).

## Still owed

**How a balance that is a sample is presented**, so a caller cannot mistake it for a promise. A
pooled balance is true when read and may be false the instant after, a sibling having spent against
it (D24); a reserved one is the asker's own and holds. Section 2's `Introspection` gives a run both
and distinguishes neither.

## R3, the refusal vocabulary

Fixed here, uniformly for every capability, per section 3's R3.

Fixed now, because adding a case later is a compatibility break by another route. Each token carries
a discriminating rule, not a gloss, so that a wrong one is detectable. Each says **what was wrong**
and not where the incubator decided it. The orderings below are this section's; section 7 applies
them, to an ordinary call and to admission alike.

| token                 | means, as against its neighbours                                                                                                                                                                                                                                                                                                                        |
| --------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `denied`              | what was asked for lies outside what the asker holds -- its grant for an operation, a name, or a restriction field it states for a child; its binding bound for a bound it states for a child; and, for a handle, a run it did not spawn (G10)                                                                                                |
| `exhausted`           | a limit the request is subject to cannot cover it: a spend crossing the balance it draws on, or a bound a child's grant states exceeding what the parent has left. The limit is the asker's own reserved balance where its grant states one, else the nearest ancestor's holding one, the operator's among them (section 2) |
| `precondition-failed` | the arguments were rejected on their own terms                                                                                                                                                                                                                                                                                                          |
| `failed`              | did not complete, and the implementation does not decompose why                                                                                                                                                                                                                                                                                         |

**Authority is decided before quantity**, so a call both outside its grant and out of balance is
`denied`, not `exhausted` -- a retry would never be permitted, and `exhausted` would invite one.

**A spore admitted against a declaration it does not satisfy is `precondition-failed`** (D57), not
`failed` and not `denied`. It never ran, so nothing about it failed to complete; and the asker is
not reaching past what it holds, it is handing over something the declaration cannot be satisfied
by -- a name the spore does not declare, a required one nobody supplied, a capability outside its
`requires + optional`. The parent can act on each of those, which is what separates this token
from `failed`.

**There is no token for "nothing is installed to answer this"**, because **T8** leaves no caller
able to reach one (D29).

### A refusal names what it refused

A token says what *kind* of thing went wrong. Beside it a refusal carries a **reason** naming which
one: the capability, the field of a capability, the quantity, or the handle (D26). `failed` carries
none when something simply broke -- there is nothing to decompose. The exception is a run **somebody
stopped**: the reason says who, its parent having closed it or the incubator having ended it. That
is not the run failing on its own, and a joiner can act on the difference.

**A reason is not a token, and that is the point.** The set of tokens is fixed and adding to it is a
compatibility break; a reason is a payload, so a caller that ignores it behaves exactly as it did
before and one that reads it does better. **Which quantity ran short** is what the reason carries
inside `exhausted`, and it is what a caller acts on -- waiting where a sibling may free it, asking
for more where someone can grant it, doing less where neither. That costs nothing, where a token
per case would have cost the vocabulary its closure. A deadline is never the quantity named: a
point cannot be exhausted, only passed, and nothing meters one.

**What a reason may name is what the asker already holds or wrote.** A quantity it is held to and a
capability or field of its own grant are its own surface and its own request; naming one tells it
which part of what it holds was at fault, not what anyone else holds. That is the whole of the
claim, and it is narrower than *tells the asker nothing new*: a refusal is an answer, and an answer
carries information by existing. A stale handle is the plain case -- being refused one tells the
asker its child has ended, which nothing else in the model tells it, section 11 being unwritten.
What a reason never names is another principal's grant, another run's balance, or which side of the
trust boundary answered (section 3).

`failed` is where future growth goes: the set is fixed against adding a *distinguishable* case, not
against future conditions, which arrive inside it.

### Admission answers in this vocabulary

Admission answers with the same four words as any other refusal (D26), which matters because a root
run is admitted with no call having been made: the operator asks directly. The **spore and the grant
are its arguments**, whether a spawn call reached it or the operator's request did (section 2). Its
failures place these:

| admission fails because                                                                    | token                 |
| ------------------------------------------------------------------------------------------ | --------------------- |
| a capability name, or a field of a restriction, is wider than the parent's grant | `denied`              |
| a stated bound is wider than the parent's binding bound **less what the holder permanently occupies of it** (D52) | `denied`              |
| a stated bound exceeds what the meter the parent draws on has left                         | `exhausted`           |
| `runs spawned` or `live runs` cannot cover one more run                                    | `exhausted`           |
| a field carries a value of the wrong shape -- the reason names that field                  | `precondition-failed` |
| a bound names a capability the request does not -- the reason names that quantity          | `precondition-failed` |
| a `requires` name is absent -- the reason names that capability                            | `precondition-failed` |
| a declared field minimum is not met -- the reason names that field                         | `precondition-failed` |
| a stated `live runs` bound is zero, leaving the run no room to exist (D49) -- the reason names that quantity | `precondition-failed` |
| a capability name lies outside the spore's `requires + optional` -- the reason names that capability | `precondition-failed` |

**`exhausted` reaches a call and a delegation at different moments.** A call reserves nothing
(D53), so a spend is charged as it happens and refused where it would cross the bound, wherever
that falls; a stated bound the parent cannot cover is refused outright at admission (D18), positive
balance or none.

**Admission's `denied` is the narrowing invariant, not `permits`.** R6 limits `permits` to a demand
read off a call against the caller's own restriction; the invariant instead compares the grant
being *handed on* against what the parent may pass on. Both can refuse a spawn call and both place
`denied`. Whatever narrowing fields spawn is given, `permits` will govern those and the invariant
will still govern the grant.

**At a root every row can fire**, the operator being a parent like any other: it states bounds,
holds meters and is drawn on by every root run (section 2). Only its *capability* half is special,
being the top relative to the installed set -- which is why a name with nothing installed is outside
it, and a spore that declared the name is `denied` it. A name the spore never declared is rejected
on the request's own terms first, as `precondition-failed`: section 7 fixes that order.
