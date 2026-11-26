# 7. The state model, axioms and theorems

Sections 4 to 6 give an algebra and the sets that instantiate it. The verbs the rest of the document
uses -- charge, hold, spawn, terminate -- act on a state none of them defines. This section supplies
it, says what the model assumes without being able to check it, and proves what follows.

## The state

A **configuration** is what the incubator holds at one instant:

- the **installed set** -- which capabilities have an implementation, fixed before the incubator
  runs and the same in every configuration it reaches (D44). Not which party has it: how the
  incubator answers a capability, itself or by dispatching, is the implementation's own business and
  no configuration records it (D37);
- what each installed capability **declares** -- its operation surface, its narrowing fields and
  their shapes, its spend dimensions and their kinds, fixed with the set it belongs to;
- the operator, and the runs that are live;
- for the operator: its capability half, which is the top relative to the installed set; the
  **reservable** bounds it holds itself to, with the meters they open -- it is metered like any
  parent (section 2) -- and its **point**, where it states one, which composes downward by the meet
  like any other bound (T7);
- for each live run: its grant, its parent, its **meters**, and the **holds** taken out of them;
- for each live run and each ceiling quantity: **what it currently holds** of it, and **which meter
  that was taken against**, which is its applicable meter for that quantity;
- for each live run: its spore, which names what it runs, and the point its deadline resolved to at
  admission. A run's stored grant is the one it was admitted with, with nothing masked out of it:
  admission refuses a grant naming a capability the manifest never declared (D18), so nothing in it
  is inert and nothing has to be recomputed. What of it is fixed for the run's life is next.

A run's **grant** is fixed when it is admitted, **both halves and without exception** (D48): what a
run may do is settled before it starts and changes only by ending it and admitting another. T4, T7
and T8 all rest on this. Write `restr_p(c)` for the restriction on capability `c` in **principal**
`p`'s grant -- a run's, or the operator's. Over principals and not over runs, because the topmost
holder of any chain is the operator.

### Meters

A meter exists for one **principal** -- a run, or the operator -- and one **reservable** quantity, a
budget or a ceiling (section 6), exactly where that principal's grant states a bound on it. Over
principals and not runs, because the walk from a run to the nearest meter above it must be able to
end at the operator, which is what lets an operator bound what it admits (section 2). It has three
terms:

```
balance  +  held  +  in use  =  the bound the meter was opened at
```

The equation is not true by construction: three terms move independently, and that their sum is
preserved by every transition is **T2**.

**G1 -- no amount here is negative**, neither a bound nor an amount passed to `spend`, `take` or
`release`. For a bound it follows from the shape its quantity declares (section 4), whose bottom is
zero. For the rest it is an **assumption**, not a check: nothing refuses a negative amount, and a
spend's amount is reported by capability code the model trusts (D5). T1's proof reads it, which is
why it is named rather than left silent.

A run's meter is opened by `admit`. The operator's is given rather than opened by a transition, the
operator having no admission of its own -- see *Where a configuration comes from*, below, which is
why the proofs take their base case there.

**`in use` is one number kept two ways.** For a **budget** it is cumulative and never returns: what
the meter's drawers have spent while they lived, together with what every sub-meter opened out of it
settled back on terminating -- a total no configuration keeps, which is why it accrues here (T3).
For a **ceiling** it is the **sum of the holdings taken against it**, which is the same set, every
holding being taken against its holder's applicable meter. The configuration records the holding
*and the meter it was taken against* per run -- without it nothing could say whose use to subtract
when a run dies, and a ceiling would ratchet to exhaustion as runs came and went.

A meter's **drawers** are the runs whose spending it takes: its holder, and every descendant between
them left silent on the quantity. A run's **applicable meter** for `q` is the nearest meter for `q`
at or above it: its own where its grant states a bound, and otherwise the nearest ancestor's. **A
run may have none** -- D8 makes an omitted bound the normal case, and a run under an operator that
bounds nothing has no meter for that quantity anywhere above it. Such a run is **unmetered** on `q`:
it takes no hold, its spends move nothing, and **T1 to T3** -- the theorems about meters -- claim
nothing about it. What it may *do* is bounded like anyone's: T4, T5, T7 and T8 are about authority
and reach it equally.

The two are one relation read from either end: a run's applicable meter is the one it is a drawer
of. **The drawers rule** follows: a meter falls only by an act of one of its drawers -- every
transition that lowers a balance acts on the applicable meter of the run performing it, and a meter
that run is not a drawer of has a nearer one between. No sibling and no other branch reaches it, so
a run whose grant states a bound keeps the whole of what that bound reserved, which is what makes
T1's bound mean something to the run that stated it.

**The claim is about who acts, not who benefits**, which is the reading that makes admission fit. A
child that states its own bound is no drawer of its parent's meter, yet admitting it lowers the
parent's balance -- that act is the parent's. The child's own `live runs` slot is the child's, taken
against the meter it is a drawer of.

**The clock is ambient and not configuration.** `admit` reads it to resolve a duration into a point
and T7 reads it for the admission instant, but no transition sets it and no configuration records
it: it advances on its own, which is why "every change to a configuration is one of the transitions
below" stays true. Two configurations differing only in what the clock reads are the same
configuration.

### Where a configuration comes from

An **initial configuration** has **some installed set containing `spawn`**, whose `open` dispatches
to admission (section 5) so that a run can delegate at all; the operator's grant, which is the top
relative to that set on the capability half together with whatever bounds the operator states; one
meter for each **reservable** bound it states, opened at that bound with `held` and `in use` empty;
its point where it states one; and no live runs. The operator's grant and bounds are given, not
transitioned to: the operator has no parent to be admitted by. It is **normalized like any other
grant** (section 4), so a quantity it leaves unbounded opens no meter.

The capability half the operator's grant is the top of therefore never moves, and a dimension it
means to cap is one it can state a bound on from the outset.

A configuration is **reachable** if it is initial, or results from applying one of the transitions
below to a reachable configuration with that transition's guards holding. **Every theorem in this
section is a claim about every reachable configuration.** Most are proved by induction on the number
of transitions taken to reach one: the base case is an initial configuration, and the step is by
cases on the transition. The rest compose along the tree instead, inducting on a run's depth, which
D35 allows and which each such proof names where it starts -- T4's second half and T7's first do
this, and a proof that composes still owes an argument that what it established survives every later
transition, which is what T7's second half is. Where a proof says *by the hypothesis* it means the
theorem holding of **every** meter or run of the configuration before the step, which is not always
the one the case is about -- a run's termination is settled against its parent's meter using what
the hypothesis gives about the child's.

## The transitions

Every change to a configuration is one of these.

**No transition moves the installed set** (D44), so a reader looking for one here will not find it:
what an incubator answers is settled before it runs.

**G10.** A handle names a **live** run the bearer spawned, and nothing else, so a sub-microbe is
reached by its parent and by nobody else (D31) and a handle does not outlive what it designates.
Parent, not run: a root run's parent is the operator, which reaches it by its own act rather than by
a call, as at admission. This is what discharges R13: a handle names a run whose parent its bearer
is, and one naming any other is refused, so forging it buys nothing.

**`call(run, capability, operation, arguments)`.** **A call reserves nothing** (D53): what it spends
is charged as it spends it, and a spend that would cross a bound is refused then. So the steps below
decide only whether the call may happen at all, and none of them moves a term.

**The name comes first because every check after it reads that capability's declarations**, and a
caller that does not hold it must learn nothing about it (D26).

1. `capability` is absent from `run`'s grant -- **`denied`**;
2. `permits(restr_r(capability), this call)` is false -- **`denied`**, the reason naming the field
   whose demand did not fit;
3. **G10**, where an argument is a **handle**: it names a run this one did not spawn --
   **`denied`**;
4. otherwise, dispatch.

Steps 1 to 3 move nothing, so a refusal costs the caller nothing (D50).

**`spend(run, quantity, amount)`.** A **budget** only: moves `amount` from the applicable meter's
`balance` to its `in use` -- `fuel` as a guest runs, whatever a capability's code reports while
answering a call, and the one `runs spawned` that `admit` charges.

**G2.** A spend does not exceed the balance it draws from. **G3.** Where the run is unmetered on the
quantity there is nothing to draw from and nothing to check: the spend moves nothing and is not
refused. **G13** applies, as for `take`: a budget is what `spend` moves.

**`take(run, quantity, amount)` / `release(run, quantity, amount)`.** A **ceiling** only, and the
pair section 2's *spend dimension* means by "taken and released". `take` moves `amount` from the
balance of the **run's applicable meter** for the quantity to that meter's `in use` and adds it to
what this run **holds** -- which lives in `in use`, not in `held`, `held` being reservations alone;
`release` returns it to **the meter that `take` drew from** and subtracts it.

**G13.** **A transition moves its own kind and no other**: `spend` a budget, `take` and `release` a
ceiling. A run takes and releases `memory`, which it grows and frees as it runs, and any ceiling a
capability declares, which that capability's code moves while answering a call to it (D55) --
exactly as `spend` reaches that capability's budget. **`live runs` is excepted**: a holding against
it moves at `admit` and `terminate` and nowhere else (D51), because a run that released the slot it
occupies could then spawn its whole allowance while still alive, and G5 would say nothing, since it
holds exactly one. Without the kind half a spend against a ceiling would add to `in use` with no
holding behind it, which is not a looser rule but a false T3.

**G4.** `take` does not exceed the balance of the meter it draws from -- which is what makes a
ceiling bound a ceiling. **G5.** `release` does not exceed what **this run** currently holds, so one
silent sibling cannot release another's. **G3** applies as for `spend`.

**What was spent is spent, however the call ended** (D50). A call reserves nothing, so there is
nothing to give back and a failed call is not refunded; the refusal token plays no part in what it
cost. A call refused by a guard costs nothing for a different reason: its steps move nothing.

**`admit(parent, spore, grant)`** is what the spawn capability's **`open`** dispatches to, and
answers with a **handle** to the run it creates (section 5). The `parent` is the run that requested
the child -- so a run not granted spawn cannot reach it -- or, at a root, the operator, whose
request is not a capability call (section 2). **Admission charges the spawn's own two dimensions
itself** (D45), and nothing deducts from the balance between its check and its charge.

Checks, in this order, and a failure is a **refusal in section 5's vocabulary**, which fixes the
token each places -- answering the spawn call, or the operator where there is none. **The checks
move nothing**: a refusal at any of them leaves the configuration unchanged.

A duration the grant states on elapsed real time is **resolved against the admission instant before
any of this**, since its bound is the point and not the duration (section 2): the check below
compares points, and the move records one.

- **A grant at all.** Each field's value is of that field's declared shape (D18); no bound names a
  capability the request does not name; no capability name lies outside the spore's
  `requires + optional` (D18); and no stated `live runs` bound is zero, a run having to occupy one
  unit of the ceiling it is under (D49), so a request for a run with no room to exist asks for
  nothing that could be. All four precede every check that compares, and all four are
  `precondition-failed`: the request was rejected on its own terms;
- **Authority** -- the narrowing invariant, in section 4's order: each capability name present in
  the parent's grant **and its restriction no wider fieldwise**, and each *stated* bound no wider
  than the parent's binding bound **less what the holder permanently occupies of it** (D52) -- one
  for `live runs` under a run, which holds its own slot for life, and zero for every other ceiling
  and at the operator. What exceeds that can never be granted, so it is `denied` and not
  `exhausted`. The invariant's second target -- a reservable bound against what the parent has left
  (section 4, D24) -- is the child's-reservations check below, split out only because section 5
  gives it a different token, and it is where **transient** occupancy is caught: a parent holding
  six of its eight has two to give, and a child asking eight waits rather than being refused
  outright;
- **The spawn's own cost**, where the parent has an *applicable* meter for the dimension: its
  `runs spawned` meter has a balance to spend one from (**G2**);
- **The child's reservations**, where the parent has an *applicable* meter for the quantity. **G8.**
  A delegation hold does not exceed the balance of the meter it is taken from, **as the cost above
  leaves it** -- so a child cannot reserve the balance its own spawn is about to consume;
- **The child's own slot** (**G4**), where it states no `live runs` bound: its parent's applicable
  meter has a unit left to take. Where it states one, the slot is the first unit of its own meter,
  which it has because a stated zero is refused among the preconditions above (D49) -- strictness
  bounds the stated bound from above and says nothing about its being at least one;
- **Declarations** -- every `requires` name present, and every declared field minimum met (D36). An
  `optional` name the grant does not carry is no check at all: the spore said it could live without
  it, and whether admission must say which it got is Q1.

The requested grant is **normalized before any of this** (section 4), so every check above reads the
grant in canonical form. A bound written at `unbounded` is deleted there, being the same grant as no
bound at all (D8): it takes no reservation, and comparing before normalizing would refuse it as
wider than the binding bound -- the ordinary case D8 declines to refuse. A bound that survives
normalization is finite, so a finite bound on a capability the grant does not name is still refused
(D18), which is the case that rule exists for.

Every check having passed, the state moves. **The child first**, since the meters and the slot below
are its own: **the grant as normalized above**, every name in it having survived the checks, so
nothing inert opens a meter; its parent; its spore; and its deadline point -- the one resolved above
where its grant states a duration, and otherwise the parent's, inherited. **Every run has a point**
where any ancestor set one, which is what T7 reads. **Admission answers with a handle to the
child**, which is a reference to it and nothing besides -- no state holds handles, and G10 is what
makes one worth anything. **Then the spawn's own budget cost**: spend one `runs spawned` against the
parent's meter. **Then the child's meters**: for each stated bound of a reservable kind, open one at
that bound and take a delegation hold out of the parent's, for which the cost just charged has left
room. **Last the child's own slot**: it `take`s one `live runs` against **its applicable meter** --
its own, where it just opened one, and otherwise the nearest ancestor's -- which `terminate` step 1
releases against that same meter.

**A run occupies a unit of the ceiling it is under, itself included** (D49). So a child that states
`live runs: k` holds `k` out of its parent and spends the first of them on itself, leaving `k - 1`
for everything below; a child that states none joins its parent's pool and costs one there. This is
why the slot is taken last: the meter it is taken against must exist first.

**Where the parent has no applicable meter for a quantity, the child's meter still opens** -- at the
bound its grant states, with no delegation hold out of anything. T2 and `terminate` step 2 both read
that case.

**All four spawn operations are calls** (D47), so each passes the steps above before its dispatch is
reached. What they dispatch to is this section's own transitions rather than an implementation's
code -- `open` to `admit`, `start` and `join` to the two below, `close` to `terminate` -- which is
why no obligation on a realization reaches them (section 8). **The operator's acts on a root are not
calls** (D47): it admits one and drives one from outside, and no step above governs that.

**`start(run, handle, arguments)`**, whose dispatch hands the arguments to the live run the handle
names and returns at once. **`join(run, handle)`** waits for that work and answers with its result.
The synchronous form is the two in sequence and no operation of its own (D30, section 5); the pair
is what lets a parent hold a handle without being blocked on it.

A handle whose target has ended names no live run, which is G10's refusal and not a second one.
Arguments arrive at `start` and nowhere else.

**`close(run, handle)`**, whose dispatch is `terminate` on the run the handle names, **wherever that
run is** -- it is not waited for and gets no say (D30). What a joiner sees when the run it joined
was ended this way is section 11's.

**`terminate(run)`.** Ends `run` and every run below it. Reached three ways: the run **completes**,
which is not the same event as answering a call -- a run answers every `call` and lives on, and what
marks it finished is section 11's; its parent **closes** it; or the **incubator** ends it, also
section 11's. In order:

1. release everything each terminating run currently holds on every ceiling, each against the meter
   it was taken against -- which is how a ceiling stops ratcheting;
2. **deepest first**, for each terminating run and each meter it holds: where a delegation hold was
   taken for it, move, for a **budget**, its `in use` to the `in use` of the meter that hold came
   from and the rest of the hold to that meter's `balance`, and for a **ceiling**, the whole hold
   back to that meter's `balance`, step 1 having emptied it. Where no delegation hold was taken the
   meter is simply removed, there being nothing above it to settle into;
3. remove the runs.

Order matters in step 2: a nested descendant must settle into its parent before that parent settles
into its own, or its consumption is credited to a meter already gone. Section 11 owns what causes a
termination.

## The axioms

What the model assumes and cannot check. Section 8 records what they oblige a realization to supply.

**A1 -- Sole channel.** An instance **causes an effect** only through a **capability call and its
answer**, which the incubator carries. What it **returns** through its outward faces is no effect
but its result (section 2), so the one channel is the whole of it: no other carries an effect (R11).

**A3 -- Fidelity.** An implementation does what its interface says -- **and demands of a call what
that call will actually do**, the `mount` it presents being the one it touches -- and returns no
more under a narrower field than under a wider one. These are the first two of R12's three
obligations; the third, that a capability confers the use of a credential and never the credential
itself, is no axiom because no proof here uses it. **Only the first clause is used below**, by T5,
which needs the demand to be truthful as much as the operation, and read without acting: `permits`
compares the demand the capability's own code supplied and nothing else (section 2), and that code
runs before the comparison. The second is what section 2's third reading of `<=` rests on. Section 8
records what both oblige a realization to supply, as O2 and O3.

## The theorems

A transition whose guard would be violated does not occur: the guards are preconditions. What is
answered when one fails is section 5's vocabulary, and where the guard was reached through a call or
through admission the steps above name the token each check places. `fuel` and `memory` are spent by
guest instructions and by a growth, so reaching either mid-computation leaves no call to refuse, and
what happens then is section 12's.

Each states a non-trivial consequence and argues it from an induction over the transitions, a
composition along the tree, or a guard without which it would be false (D35).

**T2 and T3 are proved first, and T1 uses both.** T2 is an identity, which a model with the wrong
meanings for its terms would satisfy just as well; T3 is what ties the terms to what is actually
held, which is why T1's statement reads its inequality through T3 and its proof reads a terminating
run's empty `held` off T3's own clause.

**`terminate` is three steps, and the proofs below reason about the instants between them.** A
configuration is what stands between transitions, not within one, so each of those proofs is an
inner induction over the three steps, in order. Two facts make the instants legible and are used
without restating: **steps 1 and 3 lower no balance** -- `release` only returns, and removing a run
moves no term -- so a claim about a balance at the start of step 2 is the claim the hypothesis gives
for the whole transition; and **every ceiling holding against a dying run's meter belongs to its own
subtree**, being the holdings of its drawers, so step 1 empties that meter's `in use` rather than
part of it.

**T2 -- Conservation.** In every reachable configuration, every meter satisfies
`balance + held + in use = the bound it was opened at`.

*Proof.* Induction on the number of transitions from an initial configuration.

*Base.* The only meters are the operator's, each opened at the bound it states with `held` and
`in use` empty, so each sum is its bound.

*Step*, by cases on the transition, showing that each meter the transition keeps keeps its sum, and
each meter it opens satisfies the identity when opened. A meter the transition removes carries no
obligation, the claim being over the meters a configuration has.

- `admit` opens each of the child's meters at the bound its grant states, with `held` and `in use`
  empty; and where the parent has an applicable meter for that quantity, takes the delegation hold
  there by moving that bound from `balance` to `held`. Both sides are a move within one meter or an
  opening, so no sum changes. The spawn's own cost is a `spend` and a `take`, below.
- `call` moves nothing: it decides whether a call happens. Every spawn operation is a call (D47) and
  so is this case; what each dispatches to is its own case here, `open`'s being `admit` and
  `close`'s being `terminate`.
- `start` and `join` move no meter term: one hands arguments to a run and the other waits on it.
- `spend` moves `held` or `balance` to `in use`.
- `take` moves `balance` to `in use`; `release` moves it back.
- `terminate` is three steps. Step 1 releases every ceiling holding a dying run has, which is the
  `release` case. Step 3 removes the runs and moves no term. Step 2 removes the delegation hold `H`
  from the parent's `held` and, **for a budget**, adds the child's `in use` to the parent's and the
  remainder to the parent's `balance`. For the parent's sum to be unchanged, the two must together
  equal `H` -- that is, the child's meter must have `held` empty when its turn comes, which is T3's
  `held` clause. With `held` empty, the hypothesis gives `balance + in use = H`, and the remainder
  is that `balance`. **For a ceiling** step 1 has emptied the child's `in use`, so the whole of `H`
  returns to the parent's `balance`.

No case changes a sum, which with the base case gives the claim. []

**T3 -- Accuracy.** In every reachable configuration, a meter's **`held`** is the sum of the holds
outstanding against it, which is the delegation hold of each live run whose meter was opened out of
it. Its **`in use`** is, for a **budget**, the total ever spent through it -- by its drawers while
they lived, and by every sub-meter that has since terminated into it. That total is a history no
configuration keeps, which is why `in use` is where it accumulates: a live sub-meter's spending sits
inside its hold until it terminates, which is why `held` covers it meanwhile. And for a **ceiling**,
the sum of the holdings **taken against it**, each of which is non-negative (**G5**). Drawers are
the budget clause's; a ceiling's holdings are attributed by the meter they were taken against, which
is its holder's applicable meter for every ceiling alike.

*Proof.* Induction on the number of transitions, as above.

*Base.* Every operator meter has its whole bound in `balance`, with `held` and `in use` empty, and
there are no runs, hence no holds, no drawers and no holdings. All three clauses hold of empty sums.

*Step*, by cases, for each clause.

- **`held`.** `admit` is the only transition that takes a hold, and it records the hold in the
  configuration in the same step it moves the term; `terminate` step 2 removes one, likewise
  together. No other transition touches `held`: step 1 moves a ceiling's `in use`, and step 3 moves
  nothing. That the two stay in step is the clause.

  One consequence T1 and T2 both use: **when step 2 reaches a run, that run's own meters have `held`
  empty.** Only one kind of hold can stand against them -- a delegation hold taken out of one for a
  descendant, which step 2 removes at that descendant's turn. Step 2 is **deepest first**, so every
  such turn came first.

- **A budget's `in use`.** `spend` moves an amount to `in use` in the same step it leaves the hold
  or the balance of the meter whose drawer spent it. `terminate` step 2 adds a dying run's `in use`
  to the meter its delegation hold came from, which is how a sub-meter's final consumption arrives.
  Step 2 runs **deepest first**, so it arrives before the meter it arrives at is removed.

- **A ceiling's `in use`.** `take` and `release` move a run's recorded holding and the meter's term
  together, so the sum of holdings tracks the term; `G5` refuses a release exceeding what the run
  records, so no holding goes negative and the sum is of non-negative parts. `terminate` step 1
  releases everything a dying run holds, before step 3 removes it. []

**T1 -- Safety. A bound bounds**, every amount capability code reports being non-negative (**G1**,
an assumption the model does not verify). In every reachable configuration, every meter has
`balance >= 0`; equivalently, by T2, `held + in use <= the bound it was opened at`. With T3, which
says what those two terms count, this is the claim that **what is actually held and spent against a
meter never exceeds the bound it was opened at**.

*Proof.* Induction on the number of transitions.

*Base.* Each operator meter has `balance` equal to its stated bound, and a bound is a value in the
quantity's shape, whose bottom is zero (section 4), so `balance >= 0`.

*Step.* Only three transitions lower a balance, and each is guarded against lowering it past zero:
`spend` by **G2**, `take` by **G4**, and `admit`, whose delegation hold is **G8**'s and whose own
spawn cost and child slot are a spend and a take covered by the first two. **G3** is the unmetered
case: a run with no applicable meter has no balance to make negative.

The transitions that *raise* a balance need **G1**, which is an assumption and not a check (above).
`release` returns an amount to the meter it was drawn from, and G5 bounds it by what the run holds;
a **negative** amount passes G5 and lowers the balance instead of raising it. T1 therefore holds of
every amount capability code reports being non-negative, which the model does not verify (D35).

The remaining cases raise a balance, leave it alone, or open one. `release` raises it; `start` and
`join` move no meter term, and `close` is `terminate` on the run its handle names, so it is the
`terminate` case below and not a case of its own. `admit` **opens** a child's meters, which is not a
move at all: each is created with `balance` equal to the bound its grant states, non-negative for
the reason the base case gives. One case is left, and it is the one worth doing:

- `terminate` step 2 **for a budget** returns `H - U` to the parent's balance, where `H` is the
  delegation hold and `U` the child's `in use`. This raises the parent's balance only if `U <= H`,
  which is not about the parent's meter at all. The child's meter has `held` empty when its turn
  comes (T3), so by T2 its `balance` and `U` sum to `H`; and the hypothesis, applied to **that**
  meter in the configuration before the step, gives `balance >= 0` and hence `U <= H`. **For a
  ceiling** step 1 has emptied the child's `in use`, so the whole of `H` returns. Step 3 removes the
  runs and lowers no balance.

Every case keeps `balance >= 0`, which with the base case gives the claim. []

**T4 -- Confinement.** In every reachable configuration, for every run `r`, every ancestor `a` of
`r`, and every capability `c`, `restr_r(c) <= restr_a(c)`, the ancestor being a run or the operator.
No run holds authority no ancestor held.

*Proof.* In two parts: the claim at one edge, then along a path.

*At one edge.* `admit` compares each capability name **and its restriction fieldwise** against the
parent's grant and refuses what is wider (D18), so `G_r <= G_parent(r)` on the capability half in
section 4's order when `r` is admitted. It still holds afterwards, which is a claim about every
later transition and the second thing each kind of edge needs. A **run-to-run** edge: both grants
are fixed at admission and no transition alters a grant's capability half, so neither side moves.
The **operator** edge: the operator's capability half is the top relative to the installed set, and
no transition moves that set, so this side does not move either.

*Along a path.* A restriction's order is the fieldwise product of shape orders lifted with a fresh
bottom (section 4): a product of partial orders is a partial order, hence transitive. Ancestry is
finite -- a run exists only by its parent's spawn call, or at the root by the operator's request,
and the operator has no parent -- so induct on `r`'s depth. At depth one the ancestor is the
operator and the claim is the edge. At depth `n+1`, `restr_r(c) <= restr_parent(r)(c)` by the edge,
and `restr_parent(r)(c) <= restr_a(c)` for every ancestor `a` by the hypothesis; transitivity gives
the claim. []

**T5 -- Containment, under A1 and A3's first clause.** If A1 holds, and an implementation does what
its interface says and demands of each call what that call will do, then in every reachable
configuration every effect a run causes is one its grant permits.

*Proof.* By A1 every effect is a capability call. The `call` transition admits one only where
`permits` holds against the run's own restriction -- which compares **the demand the capability's
own code supplied** and nothing else (section 2) -- and by A3 both that demand and what answers the
call are what they say, so what the call does lies inside that restriction. For the **spawn**
capability the answer is this section's own transition rather than an implementation's, so A3 is not
read there: `admit` and `terminate` are checked by the guards above. []

**T7 -- Deadline collapse.** In every reachable configuration, a run's binding bound on elapsed real
time -- the meet of the stated bounds along the path from the operator to it -- is the single point
`admit` recorded for it.

**The bound this equates the point to is read now, not frozen at admission.** Section 2 defines a
binding bound as a meet over the stated bounds along the path, taken at whatever moment the claim is
made. So the claim owes two things: that the meet and the recorded point agree when the run is
admitted, and that they still agree afterwards.

*Proof.* Write `point(p)` for a principal's recorded point, `top` where none is recorded.

*That they agree at admission*, by induction on the run's depth.

*Base*, a root. Its parent is the operator, whose point is given in the initial configuration and is
not recorded by any admission. Where the root's grant states a duration, `admit` resolves it against
the clock and refuses it unless it is no later than `point(operator)`, so the resolved point is the
meet of the two; where the grant is silent, the bound is `top` and the meet is `point(operator)`,
which `admit` records. Either way the recorded point is the meet over the path.

*Step.* For a run at depth `n+1` the same two cases apply against `point(parent)`, which by the
hypothesis is the meet over the path above. Meet is associative, so the meet of that with this run's
stated bound is the meet over the whole path, and it is what `admit` records.

*That they still agree*, by induction on the number of transitions. The recorded point is written by
`admit` and read by nothing that writes it again, so only the meet can move -- and it moves only if
some ancestor's **stated** bound changes. **No transition in this section's list alters a stated
bound**, by cases over the whole list: `admit` writes a new run's grant and never an existing one's;
`spend`, `take` and `release` move meter terms; `call`, `start`, `join` and `close` act on a run or
its handle and write no grant; `terminate` removes runs. Both halves of a grant are fixed at
admission (D48), so nothing on a path can move. The meet over that path is therefore stable while
every run on it is live, and an ancestor's termination ends the whole subtree -- `terminate` ends
every run below it -- leaving no run whose path it was on. []

What happens when a point is reached is section 11's.

**T8 -- Every grant names only installed capabilities.** In every reachable configuration, every
name in the capability half of any principal's grant is in the installed set.

*Proof.* Induction on the number of transitions.

*Base.* The only grant is the operator's, whose capability half is by definition the top relative to
the installed set (section 4), and the top names exactly what is installed.

*Step.* One transition adds a grant and none moves the installed set, so one case covers it. `admit`
adds a run's grant. By T4's edge it is no wider than its parent's on the capability half, and by the
hypothesis every name in the parent's is installed; a name absent from the parent's sits at bottom
there, and nothing is `<=` bottom but bottom, so the child names no name the parent did not. []

Readiness is a different claim and is section 12's: that something answers the name is not that it
can answer now.

## Still owed

**What a call does when a spend or a take its code attempts is refused.** G2 and G4 refuse the move;
what the call then answers, and whether the run continues, is section 12's.

**What releases a capability's ceiling if its code never does** (D55). A holding taken while
answering a call and not returned is held for the run's life, and `terminate` returns it with
everything else -- so nothing leaks past a run, and within one the capability simply runs out of its
own ceiling. Whether that is the rule or only what is left when no transition says otherwise is
section 11's or 12's: this section models the move and not the dispatch that makes it.

**What a call does whose arguments cannot be read.** The steps above have no place for it: reading a
demand off a call is the capability's own (section 2), and nothing here says what happens when that
reading cannot be done.

**`join` where nothing was started, and `start` against a run already working.** Neither has a guard
here, and what marks a run finished is section 11's -- so whether the model wants an answer at all
is settled there.
