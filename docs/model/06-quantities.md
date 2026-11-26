# 6. Quantities: kinds and composition

Section 2 defines a quantity as a named measure of a run whose bound the incubator checks, with a
**kind**. This section fixes what a kind is: how the measure accumulates across a run and its
descendants, and what follows for enforcement. Three kinds, and every quantity has exactly one.

## The three kinds

| kind         | what accumulates                                              | what a stated bound settles on termination     |
| ------------ | ------------------------------------------------------------- | ---------------------------------------------- |
| **budget**   | consumption, cumulatively over a subtree                      | the unspent remainder returns                  |
| **ceiling**  | what is held at one instant, summed over the live subtree     | the whole hold returns                         |
| **deadline** | nothing: elapsed real time passes whether a run spends or not | not reservable: the parent's clock runs anyway |

Every kind's bound is a value in that quantity's shape and meets along the path the same way
(section 4). What differs is what accumulates under it, and what a reservation settles.

A deadline's bound is a point, a written duration being resolved against the run's start (section
2), which is what lets it meet like the others. A parent bounded at ten seconds that delegates after
eight has two: a child writing five resolves past the parent's point and is rejected, one writing
two or less gets what its grant says, and one writing nothing inherits the parent's point and has
the same two. A parent gives a child no more than it has left, which is true of every quantity.

A quantity's kind is fixed where the quantity is declared, and is the same for every run that holds
a bound on it.

## Charging

A budget's spend is charged against every bound on the path (section 2). An implementation moves the
called capability's **declared** spend dimensions against its caller; what it consumes below that
line is charged to nobody, which keeps an implementation's internal shape off the caller while the
cost of what it was asked for stays on.

That is about an implementation, not about a child. A child whose grant states a bound was charged
for at spawn and spends against its own hold; a child the grant is silent on draws on the pool as it
spends, like any other descendant.

A ceiling is not charged as it is used -- what binds is what the subtree holds now -- though a
stated one is still held out of its parent at spawn. A deadline is neither charged nor held.

## What a delegation reserves, and what a call does not

A **delegation** is the only thing that reserves. It states a bound in a child's grant, and a
grant's text is its force (D24), so a stated bound the parent cannot cover is **rejected** rather
than trimmed: admitting it would issue a grant that cannot be honoured -- D18's rule that an
over-broad request is rejected and never clamped.

A **call** reserves nothing (D53). What it spends is charged as it spends it, and the spend that
would cross a bound is refused then, so a run's concurrent calls race for whatever the pool has
left and the bound holds across all of them. A caller cannot ration its own budget between its own
calls, and nothing in the model needs it to. A **ceiling** a call takes is not a reservation
either: it is taken as the call takes it and released when the capability's code releases it
(D55), and a ceiling is checked on growth against what the subtree holds then.

Section 10 owns the mechanism.

## What every run is bounded on, whatever it was granted

Three quantities, and the set is closed (D23). They are what a run consumes by **existing**, so
every run carries them and no capability declares them.

| quantity          | kind     | without it                                                                                                           |
| ----------------- | -------- | -------------------------------------------------------------------------------------------------------------------- |
| `fuel`            | budget   | no measure of compute a wall clock cannot distort: a deadline bounds a runaway loop too, but by how fast the host is |
| elapsed real time | deadline | a run blocked forever                                                                                                |
| `memory`          | ceiling  | the host is exhausted                                                                                                |

`memory` is the bytes a run currently holds, checked when it grows and released when it frees. A
high-water bound would differ in never releasing, so a parent would never get its hold back; the
peak belongs in the run record.

Every other quantity comes with a capability and is named by it. That is the whole division: a
quantity is one a run has by existing, or a dimension of something it was granted. **Who counts it
is not a third thing** -- an incubator answers a capability, and how it does so is invisible to a
microbe (section 3), so it cannot be what sorts quantities either.

## Stated or silent, and what happens when the bound is reached

A *stated* bound is held out of the parent at spawn, so outstanding reservations plus the parent's
own use can never exceed what it holds: a parent with 10GB that states 1GB for a child has 9GB left
until the child terminates, and cannot promise ten children 10GB each on the bet that they never
peak together. Delegation is a division of what the parent has, for a budget and a ceiling alike.

A **silent** bound takes no hold. The child draws on its binding bound -- the tightest anywhere
above it (section 2) -- alongside every other descendant doing the same, and they compete. That is
over-commitment, and a parent may choose it deliberately, where it cannot predict how its children
will divide the work. Elapsed real time is outside all of this: it pools nothing, no run's use of it
reducing another's, and there is nothing to divide.

When a pooled bound is reached, the call that would cross it is refused `exhausted` (section 5), so
whichever run asks next bears it and nothing is terminated by the pool running out. That holds only
where the spend passes through a call: `fuel` is spent by guest instructions, of which issuing a
call is only some, and `memory` by a growth, so reaching either mid-computation leaves no call to
refuse. What happens then is section 12's.

## What the incubator does not enumerate

Beyond the set above, metering is the **capability's** business. A capability declares its own spend
dimensions, or declares none. The incubator neither supplies a list nor requires one.

**A capability declares budgets and ceilings, never a deadline** (D55). A deadline belongs to
elapsed real time, of which a run has one. A **budget** its calls draw down; a **ceiling** bounds
what it holds at an instant and its calls take and release it -- an open handle, a live connection,
a session. No budget says that: a budget is consumed and never returned, so four connections as a
budget is four connections ever where what is wanted is four at once.

Spawn shows the shape already. Its dispatch is the model's own transitions (D47), so `admit` and
`terminate` move its `live runs`; another capability's ceiling is the same thing with that
capability's code in the place of those transitions. **`live runs` is the one ceiling a run may not
move itself** -- a run that released its own slot could spawn its whole allowance while still alive.

A quantity name is **qualified by the capability that declares it, and not by its version**:
`chat.tokens` is one name whether `chat@1` or `chat@2` is installed. So two capabilities may both
declare `tokens` without sharing a bound or colliding, and a bound an operator wrote survives a
version bump rather than going absent -- which, absence being top, would silently unbound it. The
three above are unqualified, belonging to no capability.

The cost is that two capabilities cannot share one budget: an operator wanting a single token
allowance across `chat` and `embed` writes two bounds and may be spent against twice. A coarser
bound qualified by whatever answers the capability is not offered: section 3 lets a capability's
implementation change with no grant rewritten, and such a bound would have to be rewritten on every
change.

The examples below are illustrative and bind nothing.

| capability      | plausible dimensions     |
| --------------- | ------------------------ |
| a filesystem    | mount size, file count   |
| randomness      | entropy bytes            |
| a model         | tokens, calls            |
| version control | clones, commits, rebases |
| a query engine  | rows scanned             |

**A capability that declares no dimension is unmetered on its own calls.** `fuel` bounds how many
calls a run can issue, not what they cost: issuing one is the same handful of guest instructions
whether it reads a byte or a gigabyte, and nothing charges incubator-side work against it. The bound
that tracks a blocking call's cost is the **deadline**, which any parent sets by writing a point
into a child's grant, the operator included -- and a child may write an earlier one, the meet taking
the lesser. Where neither is set the cost is unbounded, which D8 leaves to the operator.

## Still owed

A fourth kind is not foreclosed. A **rate** is the case that has come up, deferred because every
kind above is a count or a point the incubator already holds while a rate's state is time-indexed
and needs a window parameter, `10MB/s` not being a bound until one says over what interval. What a
fourth kind would have to satisfy is not stated here.

What each kind does when its limit is reached, which is section 12's to state and this section's to
name.
