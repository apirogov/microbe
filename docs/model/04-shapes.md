# 4. Shapes and narrowing

Section 2 names the pieces: a restriction is narrowing fields, each of a **shape**; a bound is a
value in a quantity's shape. This section says what a shape is, which shapes exist, what a grant is
made of, and what narrowing has to mean for the order to be worth anything. It is one algebra, which
is what lets D3 require narrowing be enforced rather than left to discipline: there is a single
operation to enforce, not a convention each capability keeps.

## A shape is a bounded meet-semilattice

A shape is the type of one narrowable value: a set of values, an order `<=` read *no wider than* and
**decidable**, since admission decides it, a **meet** `&` giving the widest value no wider than
either side, a **top** and a **bottom**.

A shape's values are **canonical**: where a universe admits two ways of writing one value, only one
is a value of the shape. One row needs this: `{/a, /a/b}` denotes `{/a}`, a prefix standing for its
whole subtree. Without it `a & a = a` is false of the other spelling, since a meet lands in
canonical form, and the laws below do not hold.

A value is also **self-describing**: it says which value it is without its universe beside it, so a
grant and a record mean tomorrow what they meant when they were written. A value written as an
index into a declared list is not, and is why the catalogue has no such row (D61).

Meet is idempotent, commutative and associative, and **total** -- every pair has one. Those laws are
why the incubator can meet along a path without caring how the path is shaped, and why the binding
bound below always yields a bound rather than an error, at any depth and in any grouping. Admission
takes no meet at all: it is a comparison, and rejects an over-broad request rather than narrowing it
(D18).

## The catalogue

The catalogue is an enumerated list, and there is no rule that generates it. Each row fixes a value
universe, an order over it, a top and a bottom; the meet follows from the order, and rows share a
meet where they happen to share one. **It holds only shapes something builds** (D61): a capability
needing another brings the row with it, designed against the need, rather than finding one standing
empty and filling it in.

| shape           | meet                     | example use                       |
| --------------- | ------------------------ | --------------------------------- |
| name set        | intersection             | permitted models, allowed methods |
| path prefix set | intersection of subtrees | filesystem mounts                 |
| ordered scalar  | the narrower             | every bound                       |

Each row's universe, top and bottom, which the promise above owes:

| shape           | universe                                        | top         | bottom   |
| --------------- | ----------------------------------------------- | ----------- | -------- |
| name set        | the names the launch declares or offers         | all of them | none     |
| path prefix set | the subtrees of the roots the launch mounts     | those roots | none     |
| ordered scalar  | a quantity bound: the amounts from zero up      | unbounded   | **zero** |

The first two are the shapes a **narrowing field** takes, and the section below says where their
universes come from. The third is the shape of a **bound**, which lives in the other half of a
grant: it is not narrowed against a universe anyone supplies but metered against a balance, and its
top is the absence of a limit rather than the extent of a thing.

A quantity bound's bottom is **zero** because a negative amount denotes nothing. A bound is written
by a parent -- the operator, or a run's own code, fixed since admission -- never by the run it
binds, and "at most minus forty" is not a narrower grant but a meaningless one.

**A value outside its shape is a type error, and a type error is refused loudly, always (D18).**
Keeping it out of the universe (D3) and refusing it loudly are one policy seen from two sides, not a
choice between them. The universe is what everything downstream reasons over, so no law here, no
comparison, and no transition ever carries the case: there is no ill-shaped grant to be narrower or
wider than anything, because an ill-shaped value is not a grant. The refusal belongs where text a
parent wrote *becomes* a grant, which is the only place such a value can appear, and it names what
was wrong rather than clamping it to something admissible or dropping it in silence. D18's
over-broad request rejected rather than clamped, and D18's grant handing over what the spore never
declared, are this rule in particular cases.

## A field's universe is read out of the launch (D60)

A narrowing field's universe is the whole of something **the operator already chose** -- the names
a spore declares, the files and spores a launch offers, the directories it mounts -- and never a
constant written into the capability that declares the field.

This is what makes *absence is top*, below, one rule rather than a convention per capability. The
name is the gate and defaults to closed; inside a name that was granted, the fields divide up what
the operator has already handed over. So an unnarrowed grant confers the whole of a thing the
operator chose and nothing beyond it, and *how much of a capability does this grant confer* is
answered by reading the launch rather than the capability's implementation. Bottom as the field
default -- which would leave an unnarrowed grant conferring nothing, and every useful grant
spelling out a universe the operator has already written down once -- buys no safety this does not
have.

Where the rule is broken the capability carries a hand-written rule instead, and the hand-written
rule is the only thing holding. A filesystem capability whose universe is the whole filesystem has
a top nobody chose, so a grant narrowing the readable set alone confers the writable set over
everything, and what stands between that and an operator is the author's discipline in always
writing both fields out.

**The universe says what exists; the grant says how much of it is held.** Keeping those apart is
what the rule is for, and they can be confused in either direction. A universe wider than what the
operator handed over leaves an unwritten field conferring what nobody chose. A universe that
*encodes authority* is the same mistake mirrored -- declare the writable directories rather than
the mounted ones and a parent handing on more than it holds is told its grant is malformed, which
is the word for a value that is neither narrower nor wider, when what is true is that it asked
past itself. So where a capability narrows along authority rather than along a set the launch
handed over, the discipline above stays the capability's own. What the rule bounds there is the
damage: a field left silent reaches the whole of something the operator passed in, rather than the
whole of whatever the host could name.

**A new narrowing field may only subdivide authority the capability already had** (D60). Grant text
written before the field is silent on it and reads its top (R4), so a field whose top admits what
the capability could not do before widens every grant ever written, with no act by anyone. A
capability that grows such a power grows a **name**, which an operator has to grant, and not a
field.

## A grant is one map, and absence is a hole the name fills (D25)

A grant is a partial map from a name to a value, where the names are a disjoint union and the value
type depends on which name it is:

```
Name             =  Cap  |  Quant
Value(c in Cap)  =  a restriction, or bottom: a record of shaped fields met fieldwise,
                    lifted with a fresh bottom that is not any record
Value(q in Quant)=  a bound: a value in that quantity's own shape
```

There is one meet, taken over the **union** of names, with every hole filled first:

```
(G & H)(n)  =  fill(G, n)  &  fill(H, n)

fill(G, n)  =  G(n) if present, else default(n)
default(c in Cap)    =  bottom   -- not granted
default(q in Quant)  =  top      -- unbounded
```

Normalizing drops every entry equal to its own default, which is one rule for both halves and gives
every grant a canonical form the meet preserves. **An omitted bound means unbounded** (D8), so a
bound written at `unbounded` is the same grant as no bound at all, and normalizing deletes it: there
is one way to say a quantity is unlimited, and it is to say nothing.

**The same rule runs one level down, inside a restriction**: a narrowing field written at its own
shape's top is the same grant as that field's absence, and normalizing drops it. The reason is the
one above -- absence reads as top, so writing top says nothing the silence did not -- and without it
two grants that permit exactly the same operations compare as different, which would cost the meet
its idempotence: `G & G` would not be `G` for any grant carrying an explicitly-top field.

The fresh bottom matters: a capability declaring no narrowing fields has a one-element record, so
without lifting, *granted with nothing narrowed* and *not granted* would be the same value and the
name could never be held at all.

**The two defaults are one principle: silence never widens.** A capability's value confers
authority, where more is wider, so the safe hole is the bottom; a bound's value is a limit, where
more limit is narrower, so a hole is the absence of a limit, which is the top. Neither lets a party
pass on something it does not itself hold, and neither lets it lift a constraint it did not itself
set.

**Intersection of capability names is a theorem, not a rule.** Bottom annihilates meet, so a
capability absent from either side meets to bottom and normalizes away -- which is exactly
intersection. Stating intersection as the rule instead is what breaks the other half: a parent that
never mentions `tokens` would drop the name, and a child that asked for 1000 would hold *unbounded*,
a meet yielding more than the child asked for and more than the path allows.

**At depth this is the whole point.** For a run `r` and quantity `q` the binding bound is a meet
over the path, of whatever length:

```
binding(r, q)  =  meet over a in root..r  of  fill(G_a, q)
```

Top is the identity of meet, so every silent ancestor drops out and the tightest bound anywhere
above binds; where no ancestor states one, every term is top and so is the result -- which is what
D8 rules an omitted bound means, and why absence-as-top is forced rather than chosen. Bottom is the
annihilator, so for a capability one silent ancestor closes it for that whole subtree. Section 2's
binding bound -- *an absent entry contributing top* -- is this.

## `permits` compares a demand against a grant, field by field

The only per-capability code in the narrowing algebra is reading, off a call, what it demands of
each narrowing field (section 2).

**R6 -- owed by section 5.** `permits(restriction, call)` is the conjunction, over the capability's
fields, of `demand(call, f) <= restriction(f)`, where `<=` is that field's own shape order. No other
form: no cross-field logic, no negation, no predicate of the capability's devising.

**Monotonicity is then a consequence, not an obligation.** If `r <= r'` fieldwise and every demand
fits `r`, then each `demand <= r(f) <= r'(f)`, so every demand fits `r'`. Narrowing a field cannot
widen what a call may do, and nothing is left to a capability author's judgement (D3).

The form is what excludes an anti-monotone check. `size_cap < 10` permits at 5 and refuses at 10, so
narrowing the cap *widens* what is permitted, while every lattice law holds and the catalogue is
used correctly. It is not of the demand-fits form. So the trusted base for permission is the
per-capability *demand reading*, and no per-capability predicate at all.

**What R6 does not reach.** Section 2's order has three clauses:

- *Every call permitted under `x` is permitted under `y`* -- discharged above.
- *Every amount spendable under `x` is spendable under `y`* -- the scalar order itself, wherever a
  bound is concerned, and needs nothing.
- *Every result an implementation may return under `x` it may return under `y`* -- an operation that
  takes no argument is where this is the only reading that can do anything: a listing offers nothing
  for a demand to be read off, so what it returns under a grant restricted to one mount is narrowed
  by the implementation or by nobody. Where an operation *could* carry the restriction as a demand
  it is written to, and this clause is left for what no demand could reach (D46). Section 8 owes it
  as **O3**.

## What absence means in a grant

The **name** is the gate. Inside a name that was granted, absence is top.

| absent                                       | means                                                      | why                                                                                                                                                                                            |
| -------------------------------------------- | ---------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| a capability name, from the grant            | **not granted**                                            | deny by default: the gate is closed unless a parent opened it                                                                                                                                  |
| a quantity name, from the grant              | **top** -- unbounded, inheriting through the binding bound | a bound can only close, so silence about one lifts nothing                                                                                                                                     |
| a field, inside a capability that is present | **top** -- the whole of what the launch supplied (D60)      | `permits` is a conjunction over the capability's declared fields, and a field the restriction does not mention has to supply a conjunct; top is the only value that leaves the others deciding -- and it confers nothing the operator did not hand over, because that is where the universe came from |

All three rows are the fill rule above: the first fills with bottom, the other two with top.

**R4 -- owed by section 5.** A field's default is not free. Adding a new narrowing field or spend
dimension leaves grant text written before it at top for that name, with no version bump (section 5)
and no act by anyone: an operator who wrote `fs { mount = /data }` has not thereby refused a `mode`
field that did not exist when they wrote it. The model therefore obliges the incubator to **report**
it when the operator deploys the capability, and what it can name is what the deployment has: the
**operator's own grant**, where that leaves the new name at top. Grant text for runs is held outside
the model -- what an operator writes to admit a root, what a spore computes to delegate -- and the
report tells the operator that such text now leaves the name unconstrained wherever it is silent. A
report and not a rejection, because rejecting would refuse a deployment over a widening the operator
may well accept, and because a delegated grant is computed by code fixed before that name existed,
which cannot name it -- there is nothing there to fix (sections 5 and 9).

By the asymmetry above, R4 reports two unlike things and must say which. A new **field** at top can
widen what is reachable: grants silent on it reach whatever its top admits, which may be more than
the operator would have written. A new **spend dimension** at top cannot -- it leaves a cost
unmetered, which is a denial-of-service surface and not an authority the operator refused.

**What R4 reports is bounded, which is what makes a report the proportionate answer.** A field's
top is the whole of something the operator handed over (D60), so the widening it reports is a
finer division of authority they already conferred -- never a power the capability did not have,
which would arrive under a name of its own and be granted or not.

**R7 -- owed by section 9.** What absence costs, which section 9 turns into admission conditions. A
`requires` name absent from the grant is **rejected**. An `optional` name absent is simply **not
granted**: a manifest survives a capability it can live without not being granted, and nothing is
removed because nothing was there. Whether admission must tell the spore which of its optional names
it got is Q1. A **capability** name in the grant the spore never declared is **refused**, and so is
a **bound on a capability the grant does not name** (D18): both are a parent handing over what the
code cannot request, and a parent that hears neither learns nothing. Were either taken quietly
instead, a meter would open for a quantity the run can never move, and a delegation hold would come
out of the parent for it, reducing the parent's own balance for the child's whole lifetime in favour
of nothing. The three core quantities are unqualified, belonging to no capability (section 6), so no
manifest has to declare them.

What survives admission is therefore the grant as it was asked for, which is what makes a run's
grant the whole of what it may attempt: nothing is masked out of it and no second map sits beside
it.

## What a grant is not

**A grant is not a shape**, because a shape is the type of *one* narrowable value (section 2) and a
grant is a map of many. It is ordered by name inclusion, fieldwise narrowing of restrictions and
narrowing of bounds together.

**The admission comparison is taken over what a grant states, never over filled maps.** Filling is
for the *meet*, where top is the identity and a silent ancestor is transparent. Reading the same
fill into `<=` would make a delegated grant silent on a bound compare as *unbounded* and be rejected
-- the case D8 declines to reject, and the ordinary one, since a manifest requests no quantities and
code fixed before a name existed cannot name it. Silence is admissible and inherits through the
binding bound (section 2).

Bounds belong to the grant order and not only to the meet: without them a child holding a thousand
times its parent's fuel would be no wider than its parent, which the narrowing invariant exists to
forbid.

**The comparison target differs by half.** A capability name is compared against the parent's grant.
A bound the child *states* is compared against the parent's **binding bound** (D24) -- the meet
along the whole path, not the single entry the parent happens to hold -- because a parent silent on
a quantity holds top for it and could otherwise hand out more than any ancestor allowed. Against
that bound **less what the holder permanently occupies of it** (D52), which is one for `live runs`
under a run, since a run holds its own slot for life (D49), and zero everywhere else. A bound the
child does not state is not compared at all; it inherits.

**A second target, where a bound is reservable.** A bound the child states on a budget or a ceiling
is compared against what the parent has **left** as well, and held out of it for the child's
lifetime (D24, section 9), so a parent can never promise more than it has. A deadline is not
reservable -- nothing is held out while the parent's own clock runs -- but is compared like anything
else, its resolved point against its parent's binding point. A parent cannot state what it cannot
honour, which is what makes a grant's text its force.

**No absolute top, but a top per installed set.** There is no widest map without a fixed universe of
names, and at any instant the universe is fixed by what is installed. Relative to it the top is
every installed name at top, and that is what the operator holds on the **capability** half -- which
is why a name with nothing installed lies outside it. Its **bound** half is ordinary: unbounded
where it states nothing, and an ordinary meter where it does. The narrowing invariant needs the
operator to hold a grant at all: the operator has no parent of its own, but its children's edges
need a parent's grant to be compared against.
