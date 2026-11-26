# 2. Vocabulary and notation

Every term is defined where it is load-bearing. This section holds the ones more than one section
uses; each later section defines its own. Where a word is defined here it carries one job, and the
Collisions table at the end lists the words close enough to be confused for one another.

Words a later section owns are used below and glossed here only so the entries read in place. From
section 4: a **meet** is the widest thing no wider than either side; a shape's **top** is its widest
value; a **partial map** may lack an entry for a name, which is not mapping it to a value; a
**shape** is the type of one narrowable value, a narrowing field or a bound. From section 7: a
**meter** is what one principal's spending of one quantity is tracked against, and its **balance**
is what is left to spend.

## Things

**Microbe** -- a computational unit defined by code plus a declarative manifest. The generic term
for a spore or an instance, used where the distinction does not matter. Not *isolated* by definition
-- that is section 7's axiom, which the model cannot check.

**Spore** -- a microbe at rest. Immutable, identified by the digest of its bytes.

**Manifest** -- the declarative half of a spore: for each capability it names, whether that
capability is required or optional and any floor it declares on that capability's narrowing fields;
and the input names it declares, which confer no authority (D9). See `requires`, `declared minimum`.

**Instance** -- the live microbe of a run. Its lifetime is exactly one run's.

**Run** -- one admitted execution: one spore, one grant, one instance. It is **called one or more
times** while it lives, retained state across those calls being the normal case (D7).

**Capability call** -- a **run** asking the incubator to act on its behalf: it names a capability
and one of that capability's operations, carries **arguments**, and receives an answer. Section 7
fixes what follows -- it is checked before anything moves, it is dispatched, and it answers with a
result or a refusal (section 5). A call reserves nothing (D53).

A run makes one; the **operator never does**. Its acts (*Operator*, below) reach the incubator from
outside and are no capability call (D47). There is otherwise one kind of call: reaching a microbe is
a call on the spawn capability like any other (D30), so a spawned run's arguments arrive with the
call that reaches it, and a root's with the operator's act.

**Implementation** -- whatever a dispatch hands a call to. A role and not a party: the incubator may
fill it itself or load code that does (D37), and which it did is not something the model has a word
for, so an implementation is named only where what it *returns* or *declares* is at stake. Spawn has
none, its operations dispatching to transitions rather than to an answerer (D47). Never a build of
the model, which is a *realization*.

**Dispatch** -- handing a capability call to whatever answers it. For every capability but one that
is an **implementation**, and which operation dispatches to what is that capability's own business.
**Spawn is the exception**: its four operations dispatch to transitions of section 7's own -- `open`
to admission, `close` to termination -- so there is no implementation behind them and nothing there
to be trusted about (D47). A root run is reached by no call, the operator not being an instance.

**Incubator** -- anything that implements this model (D37): it provides the capabilities, enforces
the boundaries, admits microbes and manages them. The party with real access to the machine and the
only one whose access is *unmediated*, and not a microbe. An operator's authority is issued by
nobody either, but reaches the machine only through an incubator. Section 3 argues this is the
trusted computing base.

**Host** -- the machine, possibly virtualized, that an incubator runs on.

**Realization** -- one concrete build of this model. It may add facts the model leaves open and may
not remove a constraint the model states.

**Principal** -- anyone who holds a grant: the operator, and every run. The incubator holds none and
issues none -- it admits, enforces and answers -- so it is not one. Section 3's confined part would
be, holding a grant of its own from the operator.

**Operator** -- the principal at the root, whose acts are: **naming** a spore digest; **requesting**
a root run and **granting** it what it holds; **driving** a root -- starting it, waiting on it,
stopping it -- from outside, by whatever command line or API a realization offers (D47); and
**bounding itself**, by stating a bound in its own grant (*Operator bound*, below), which is the
only way anything caps what it is granted across every root. It is a parent like any other in this:
it requests, and the incubator admits. Which capabilities the incubator answers is settled before it
runs and is no act of the model's (D44).

**Parent** -- the principal that requests a run and supplies its grant: the operator for a root run,
a run for anything it delegates to. A *role*, not a kind of thing: a run that can spawn is at once a
child and a parent. A parent does not admit: it *requests* a child's grant, the incubator admits,
and a parent can be rejected.

## Authority and quantity

**Authority** -- what a grant confers: the standing to make a call the incubator allows rather than
refuses. Held by a principal, carried by a grant edge, never by a value.

**Own surface** -- what a run has without being granted anything: its arguments and the env names
its manifest declared (D9), the outward faces it returns through (D10), and its own identity. None
of it confers authority its parent did not already hand it, so none of it is a capability and none
of it needs a grant.

**Introspection** -- reading the **bound and balance** one is held to, which needs no capability
however the bound got there: on the three core quantities, and on the dimensions of the capabilities
the run holds. That is how a run decides what to attempt and how much to invest in a delegated call
(D24). A deadline is no exception: its bound is a point and its balance the time to that point, and
a run reading either can measure real time. **What a run learns this way is outside what A1
claims**, which is about effects: a pooled balance moves with a sibling's spending, and section 1
excludes both that and timing.

**Effect** -- a change to something outside the running microbe, in the sense an effect system means
it. Two things are not effects. **Returning** is not: what a microbe hands back through its outward
faces (D10) is its result, the way a function's return value is not an effect. And the **incubator
is not the thing affected** when it carries a call: carrying is not being changed. So spawning a run
is an effect and writing to a mount is an effect, while reading one's own balance and returning
bytes to whoever called it are not. Section 7 states what this is for: every effect is a capability
call (A1), and that it is one the run was granted is T5.

**Capability** -- a named, versioned authority to invoke a set of operations the incubator decides
and the incubator carries, written `name@version` wherever both are meant. What separates one from
the run's own surface is reach: a capability acts past the run, the surface does not. To a microbe
it is *exactly* its name and interface version (section 5); behind that name sit an operation
surface, narrowing fields, spend dimensions and a refusal channel.

**Installed set** -- the capabilities one incubator answers, with what each declares. It is settled
before the incubator runs and is the same throughout its life: changing it means deploying again,
which is no act of the model's (D44). A capability is **available** exactly where it is in this set,
and `spawn` is always in it.

**Result** -- what a call is answered with: for a call into a run, what that run hands back through
its outward faces (D10); for any other call, what its dispatch returns. **A run that finishes badly
still answers with a result**: a non-zero exit code is something the run returned, not a refusal,
and nothing in section 5's vocabulary describes it.

**Operation** -- one callable entry in a capability's interface. Its **operation surface** is the
set of them with their types, and a version pins that surface (section 5).

**Demand** -- what one call needs, written in the narrowing fields of the capability it calls: one
value per field. It is what makes a call and a grant comparable, the two otherwise being unlike --
`read("/src/p/f.c")` and `git { repo = /src/p }` say nothing to each other until the first is read
as `repo = /src/p`. **A demand belongs to the call and not to the operation**: two `read`s of
different paths demand different things.

**A field the call does not touch is demanded at bottom**, which fits every restriction. `permits`
is a conjunction over all the capability's declared fields (section 4), so an untouched field still
has to supply a conjunct, and bottom is the only value that leaves the others deciding -- the mirror
of what a *grant* silent on a field means, which is top.

**Reading it is the capability's own.** Turning arguments into fields takes knowing what they mean,
which the incubator does not and will not; so the capability's code supplies the demand and the
incubator compares it (`permits`, section 4). That is the one place a capability's own code decides
anything in the narrowing algebra, and it is why section 8 obliges the reading to be truthful: a
demand understating what the call will touch passes a check it should have failed, and nothing can
detect it.

**Restriction** -- the narrowing data for one capability in one grant: a set of **narrowing
fields**, each of a shape (section 4). Bare "field" means one of these wherever the capability is
already in scope.

**Quantity** -- the one word for the consumable: a named measure of a run whose bound the incubator
checks, with a **kind** fixing how it accumulates across a run and its descendants (section 6).
Every quantity but one moves when a run acts; **elapsed real time** moves whether it acts or not,
which is why nothing charges against it, why no run's use of it reduces another's, and why it is the
one bound nothing can be held out of.

A **core quantity** is one of the three a run has by existing -- `fuel`, elapsed real time and
`memory` (D23, section 6). They belong to no capability, nothing is called to move them, and the
incubator measures them itself. Every other quantity comes with a capability and is that
capability's own business.

**Spend dimension** -- a capability paired with a quantity its calls move, the pairing being what
the capability declares (D55). Per capability and not per operation: which of its operations moves
which dimension is not modelled (D43). Either kind: a **budget** its calls draw down, or a
**ceiling** its calls take and release, which is how a capability bounds what it holds at an instant
-- an open handle, a live connection. Never a **deadline**, which belongs to elapsed real time, of
which a run has one (section 6).

**Bound** -- a value in one quantity's shape, stated in a grant: per-run, save for the operator's
own, below. For elapsed real time the grant states a duration and the bound is its resolution at
admission, which is the value section 4's fill, meet and normalize operate on: `fuel` is one
quantity, and each run has its own fuel bound. Every quantity's shape has a top, **unbounded**, and
a grant that states no bound is at it: there is one way to say a quantity is unlimited and it is to
say nothing (D8). A bound written at the top normalizes to silence in any grant (section 4) and
takes no reservation. What remains under a bound is its **balance**.

**Deadline** -- the bound on elapsed real time, and the name of its kind (section 6). A **point in
time**: a grant writes a duration, which admission resolves against the run's start, since "ten
seconds" is not an instant until there is a start to count from. The value that meets along the path
is therefore the point, and everything else about it is ordinary. The standing exception to
`charge`, since nothing charges against it; section 6 gives that quantity's kind.

**Grant** -- the map a principal holds, and for a run what its parent handed it: one partial map
from a name to a value, a `capability@version` naming a restriction and a quantity naming a bound.
Nothing else. It is partial, and an absent entry is not a value -- what fills the hole is declared
by the name, and section 4 gives the rule. It is **what the principal may attempt**, entire:
admission refuses a grant naming a capability the spore did not declare (D18), so nothing in a live
run's grant is inert and nothing is masked out of it. Whether a capability has an implementation
present to answer is availability (section 3), which is not a question about the grant.

**Binding bound** -- the narrowest bound one run is held to on one quantity, what is accumulated
under it being the quantity's kind (section 6): the meet of the bounds along the path from the root
to that run, an absent entry contributing top (section 4). It is a ceiling and not an allowance --
what a run may *still* spend is its own **balance** where a reservation was taken for it, and
otherwise the balance of the **nearest ancestor holding one** -- not the least on the path, since a
reservation taken for an ancestor sits in nobody else's balance and cannot be spent out from under
the runs below it. Which of those applies is the *Reservation* entry below.

**Operator bound** -- a bound the operator states in its own grant, and the only kind of limit that
is not a run's. It is an ordinary bound in every other way, and what "ordinary" means follows the
kind (section 6). On a **reservable** quantity it opens a meter, every root run draws on it, and
admission checks it and refuses `exhausted` like any other (D27): a cap on how many runs exist
across everything the operator admits is one of these, not a second mechanism. On **elapsed real
time** there is no meter for anyone to draw on and nothing to exhaust -- a point is not a quantity
that runs out. The operator's point is part of the initial configuration and composes downward the
way every bound does, by the meet: a child may state an earlier point and never a later one, at any
depth.

**Handle** -- an opaque designator the incubator issues to name one thing it gave out. A **run
handle**, which `open` returns, is **non-transferable**: only the parent that spawned the target may
use it, so a sub-microbe is reached by its parent and by nobody else and cannot be handed on (D31,
G10). It confers nothing -- it names a run, and a run has exactly one grant edge into it, so naming
the run names an edge its holder already has, and authority is still carried by that edge and never
by the value. A handle may appear as an argument only to the capability that issued it. Section 14
owes whether the model has a handle for a spore at all, and whether it would behave the same way
(Q2).

**Reservation** -- a hold against a bound, settled when the thing it was held for ends (D24). What a
child's grant **states** is held out of the parent and gives its holder a claim no sibling can take;
what it leaves **silent** takes no hold and pools under the binding bound. Elapsed real time is the
one quantity no delegation can hold out, the parent's clock running while the child's does; nothing
else about it is special, its point being compared and met like any other bound. **A delegation's
stated bound is the only reservation**: a call reserves nothing (D53), and a ceiling a call takes is
taken as it takes it rather than held in advance (D55). What settles differs by kind, which is
section 6's.

## The grant graph

**Edge** -- one relation between two nodes. A **grant edge** runs parent to child and carries
authority: the parent supplied that run's grant. A **use edge** carries only a call. Under the
confined design of section 3 a node may be a confined part rather than a run, so an edge need not
join a parent to a child (R8); otherwise every node is the operator or a run. Between a parent and
its child, both hold.

**Grant graph** -- the graph whose edges are grant edges: the operator at the root, a run at every
other node. Rooting it there makes **parent** total on runs and gives both the narrowing invariant
and charging a terminus. **A tree** -- a property, not part of the name (section 3's "The graph
stays a tree", which keeps it even under the one design that could break it); **path**, **ancestor**
and **subtree** are defined while it holds.

**Charge** -- one verb and its object: a consumable spend is *charged against* every bound on the
path from the spending run to the root (section 10), though not necessarily at the moment it is
spent. A reservation makes that traversal once and early, so a delegated budget charges the whole
path at spawn (D24) and the child's spending draws on its own balance alone. A **charge** is one
application of the verb, and how charges compose is the quantity's kind (section 6). Nothing charges
against a deadline.

## Admission and refusal

**Admission** -- the incubator's check, before any of a spore's code runs, on what a parent
requested: that the requested grant is no wider than the narrowing invariant allows, that the parent
can afford the spawn itself on the spawn capability's own two dimensions (section 5), and that it
satisfies the spore's declarations. It checks no capability's availability: every grant names only
installed capabilities, and the installed set does not move (R1, section 7). It produces a run or
rejects; section 9 gives the conditions.

**`requires`** -- the manifest's set of capabilities the spore cannot run without. **`optional`** --
those it can run without and will use if granted. The two are **disjoint**, and either may carry a
**declared minimum**.

**Declared minimum** -- a value in a **narrowing field's** shape that a manifest states the spore
cannot function below. A *floor* on a parent's grant, never a bound and never itself an authority --
admission compares and rejects, it never widens. It binds where the capability is **granted**,
required or optional alike: one nobody granted is absent, which is what `optional` means, while one
granted below its floor is refused rather than quietly dropped, so a parent is never surprised by a
capability it handed over going unused.

**Never on a quantity** (D36). How much `fuel`, time or memory a microbe needs is not knowable for
an arbitrary one, so a manifest asks for capabilities and nothing else. A spore that does know its
floor reads its own bounds and balances (D24) and stops, which puts the claim in the party that
holds it rather than in an admission that cannot check it.

**Refusal** -- the incubator's negative answer, drawn from the fixed vocabulary of section 5: to a
capability call, or to a request to admit a run. A **rejection** is admission's refusal, and no
second vocabulary (D26). It carries a **token** and a **reason** (D26): the token says what kind of
thing went wrong, the reason names which one -- a capability, a field, a quantity, a handle -- and
section 5 fixes both. A call therefore answers with its result or with a refusal, and nothing else.

## Notation

`x <= y` -- x is no wider than y. On a shape the order is section 4's, one per catalogue row; the
reading that anchors *narrow* and *wide*, which R6 and section 8's obligation together deliver, is
that every call permitted under x is permitted under y, every amount spendable under x is spendable
under y, and every result an implementation may return under x it may return under y. Section 4 says
which of the three R6 discharges and which section 8 owes.

`x & y` -- the meet, at three levels: on a **shape**, on a **restriction** and on a **grant**, each
as section 4 defines it.

`+` -- the merge of `requires` and `optional`, well-defined because they are disjoint, so no name
carries two declarations. A union of names, not a lattice join: admission asks whether the grant's
capability names lie within it, which is an inclusion and not a meet.

The **narrowing invariant** holds at every grant edge, the incubator checking it at admission (D3)
and rejecting an over-broad request (D18). It has two halves, and `grant <= parent's grant` is only
the first: capability names are compared against the parent's grant, bounds against something else.
Section 4 fixes what each is compared against.

## Collisions

Live words close enough to one another to be confused. Each is defined above or in the section
named; only what it never means is worth repeating.

| word               | never means                                                                                                                                                                                  |
| ------------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **host**           | the incubator, which the host merely runs                                                                                                                                                    |
| **bound**          | a floor on a field, a declared minimum; or a limit on authority, a restriction                                                                                                               |
| **token**          | three live senses, never each other: a refusal's word (section 5), a model's token count such as `chat.tokens`, and a credential a capability holds (section 8's O5)                         |
| **confinement**    | being held to a grant (section 3, T4) -- never containment of risk (section 1), which is isolation and narrowing together                                                                    |
| **implementation** | the incubator, which may be one among others; or a realization, a build of the model                                                                                                         |
| **call**           | an operation of the spawn capability -- the synchronous form is `start` then `join` and no fifth operation (section 5); section 7's transition of that name is the general act defined above |
