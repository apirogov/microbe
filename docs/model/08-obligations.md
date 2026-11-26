# 8. Obligations and named assumptions

Sections 1 to 7 state what the model guarantees and prove what follows. Some of it follows only
because something the model cannot check is true. This section names each of those, says who must
make it true, and says what stops holding if one does not.

## What an obligation is here

An **obligation** is a claim the model states, cannot verify, and a realization must supply. It is
one of four things the document does with a claim, and what separates them is **who could tell that
it had failed**:

| kind              | made true by              | who finds out when it does not hold                       |
| ----------------- | ------------------------- | --------------------------------------------------------- |
| a **guard**       | a transition refusing     | the caller, at once: the transition does not occur        |
| a **theorem**     | a proof (D35)             | any reader, by checking the proof against the text        |
| a **requirement** | a later section paying it | any reader, from the register, where the debt stands open |
| an **obligation** | a realization             | **no one**                                                |

The last row is why this section exists. An obligation that fails does so **invisibly**, and every
claim resting on it goes on reading as proved.

An **axiom** is not a fifth kind: it is how section 7 states an obligation where its proofs need
one. A1 and A3 are O1, O2 and O3 seen from the proof's side -- assumed there, owed here.

**Who is obliged is a realization**, but not one party within it for all five, and the difference
matters to whoever has to discharge them. O1 is the sandbox itself and O4 the incubator's own
metering, both of them whoever builds the incubator. O2, O3 and O5 are the code answering a
capability, which an incubator may not have written (D5). **Who verifies** is nobody, which is the
whole content of this section.

**Who judges** divides the same way. O2, O3 and O5 are properties of code the operator chose to
install, so the operator judges them there, by whatever means it has outside the model. O1 and O4
are installed by nobody and are judged once by whoever deploys the incubator, for everything it will
ever run.

## The five

**O1 -- the sole channel.** No effect a microbe causes leaves by a route other than a capability
call: not a shared page, not a file the incubator did not broker. Stated as **A1** in section 7 and
owed by every realization (R11).

**O2 -- an implementation does what its interface says, and demands what it will do.** What answers
a capability performs the operation it names and no other: a `read` does not write, and an operation
outside the declared surface is not reachable by naming one inside it.

**And the demand it reads off a call is the truth about that call** (section 2). This is the half
with no second line of defence: reading a demand is the capability's own, so an understated one
passes a check that would otherwise have refused it. **Reading it performs no operation of its
own**, which this clause has to carry because the reading precedes `permits`: code that acted while
working out what to declare would have acted before anything compared it to a grant, and T5 would
be false with its proof intact. First clause of **A3**.

**O3 -- an implementation returns no more under a narrower field than under a wider one.** Where a
restriction narrows a field, what comes back is correspondingly narrowed. Second clause of **A3**.

O2 and O3 are about the code answering a capability, so they do not reach **spawn**. Its four
operations are calls like any other and are checked like any other (D47), but each dispatches to a
transition of section 7's own -- `open` to `admit`, `start` and `join` to the transitions of those
names, `close` to `terminate` -- rather than to code an incubator loaded. What those do is this
document's, checked by its guards and proved by its theorems, so there is nothing there for a
realization to be trusted about.

**O4 -- an incubator meters faithfully with the numbers capability code reports.** Where that code
is the only party that knows a cost -- a model's token count, a billing API's units -- the incubator
charges what it reports (D5). The guards constrain the **amount** charged and never its truth: a
budget spend does not exceed the balance it draws from (G2), and a ceiling take does not exceed it
either (G4), so a figure reported too high is refused where it would cross, and what it can consume
first is that meter's balance -- which may be a pool a common ancestor holds, so a sibling's share
is reachable. A figure reported **too low** meets no guard, because there is nothing for a guard to
compare it against; the model charges it and never learns better. That is what makes this an
obligation rather than a check, and it is the incubator's relay that is obliged, the reporting code
being trusted for its own numbers (D5).

**O5 -- a capability confers the use of a credential and never the credential itself.** Whoever
writes a capability that holds a secret -- a key, a token, a session -- has it act on the microbe's
behalf rather than handing it over. Nothing enforces this and nothing could: the incubator cannot
recognise every kind of secret, and deciding what is one is not its job (section 1).

**How much O3 is asked to carry is a capability's own choice** (D46). Where a restriction could be
made something an operation **demands**, it is, so that a call outside it is refused by `permits`
before the operation is dispatched, and O3 is left for what no check could reach. Some of the
capability's code has already run by then -- reading the demand is its own (section 2) -- so what
`permits` precedes is the operation, not the capability. A clock is the avoidable kind: precision
stated as a field is enforced only by the implementation coarsening what it returns, while coarse
and fine reads as separate operations are refused outright. Filtering an enumeration is the
unavoidable kind, for the reason section 4 gives: an operation taking no argument offers nothing for
a demand to be read off. Preferring the check is a guideline: a capability that ignores it proves
nothing wrong, it only puts more of what a grant means where nobody can check it.

## What rests on each

| obligation | what it carries                                                                                                                                                                                                                                                                                                                                                                                        |
| ---------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| **O1**     | **T5**, and with it section 1's containment claim and section 2's *not isolated by definition*. Without O1 an effect leaves by a route no call passes through, and nothing the model proves is about that effect (R11)                                                                                                                                                                                 |
| **O2**     | **T5**, through both halves of the clause. Its proof reads A3 as *what answers a call does no more than the restriction allows*: the operation half makes a call admitted because `permits` held do what the operation named, and the demand half makes `permits` have compared the call that was actually made. An understated demand leaves T5 false with every other step of its proof intact                                                                                                                                                                              |
| **O3**     | the third clause of what `<=` means (section 2): *every result an implementation may return under `x` it may return under `y`*. R6 discharges the first clause and the scalar order the second; this one is delivered by the implementation and by nothing else, section 4 saying where it cannot be otherwise. **Not T5**, which is about effects, and a returned result is not an effect (section 2) |
| **O4**     | every quantity claim about a capability's own spend dimensions. T1, T2 and T3 are about the arithmetic of meters and hold whatever the numbers mean; what O4 buys is that the numbers mean what they say                                                                                                                                                                                               |
| **O5**     | section 1's **not a way to hand a microbe a secret**. Break it and a microbe holds the credential rather than the use of it, so what it can do with that credential is no longer bounded by any grant -- the one claim of this model that would fail without a single call being made                                                                                                                  |

**O1 is scoped to effects, and that scope is where a realization must be careful.** A1 claims no
other channel carries an effect, not that no other channel exists: section 1 already excludes
balance contention between siblings and timing. A realization supplies O1 by closing every route an
effect could take, and the excluded two stay excluded -- so a realization that needs confidentiality
against them is outside what this model offers, not failing an obligation it owes.

**T5 is the one theorem stated conditionally**, since it is the only one that reads an obligation
(section 7); everything else proved there holds whether or not these do.
