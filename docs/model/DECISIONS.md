# Standing rulings

The model's decision record: the user's rulings about **what microbe is**, the source the sections
are derived from and the authority over them. The spec-convergence skill has its own record; this
one is the model's, and its `D<n>` ids are cited only from `docs/model/`.

Each record states the ruling and quotes the words that were it. Quotes marked `[s]` are recorded
from the session summary after a context compaction and carry that caveat; unmarked quotes are
verbatim, with omitted words shown as `[...]`. Quotes marked `[p]` are paraphrased: the ruling is
kept and wording not fit for a public record is not. A record marked *(show-back)* was derived
in-session and stands by the user's approval of this file rather than by a quote.

**A record binds the abstract model unless it names another layer** (D19). Where one ruling spans
layers, the layered clause is marked in place.

---

*(correction)*
**D1 -- Least privilege and least power.** The paradigm is not "give an LLM the world and contain
it"; prefer determinism and algorithmic solutions wherever they suffice and can be formalized in
code.

> [s] "A different paradigm... rather 'principle of least privilege' and 'principle of least power'
> also in higher level sense: prefer determinism and algorithmic solutions where it suffices and is
> formalizable in code"

*(intent)*
**D2 -- Three use cases.** Seamless, efficient typed calls from ordinary Rust projects; sandboxed
fixed-purpose limited-capability tools; and minimal task-specific micro-harnesses for LLMs, where
subagents are microbes calling microbes, tools are capabilities, and LLM access is itself a
capability an incubator serves.

> [s] "for the pure computation style microbes it should be as seamlessly as possible callable from
> any ordinary Rust project... Ideally no headache with serialization and as efficient as possible.
> the other case is as I mentioned, sandboxed fixed-purpose limited-capability tools that integrate
> nicely on the host"

> [s] "the ability to use an LLM could be a plugin capability. the provider holds the secrets and
> the microbes only have some 'use the given model' API as capability, possibly with token or other
> limits"

*(intent)*
**D3 -- Enforced by construction.** Everything that can be enforced mechanically is; violation is
impossible by construction. Narrowing is one algebra operation and never a discipline,
*(realization)* owned by the incubator in one shared code path.

> [s] "we should aim for making everything that is possible 'enforced mechanically' and violation
> impossible by construction"

> [s] "narrowing is some operation on the 'resource and capability algebra' owned by the host,
> implemented cleanly in one place, held by a shared code path not discipline"

*(answer)*
**D5 -- The incubator is trusted, and so is everything it is built from.** However an incubator
answers capabilities -- itself, or with code someone else wrote -- that code is part of the
incubator, not a microbe, and putting it there is trusting it. The trust reaches as far as that code
does: code reporting a model's token counts or a billing API's units is trusted for those numbers.
The model makes no claim about anything outside the incubator and does not track where a value came
from. An incubator is **intended to meter faithfully** with the numbers such code reports, and
nothing verifies that: it is an obligation on the implementation, which section 8 records.

The design keeps the door open to confining such code later, without regular microbes noticing.

> [s] "I guess you're right about providers being more like 'kernel module' and maybe that is ok...
> that they may be WASM-based is an implementation detail... that would be honest"
> [s] "in a future iteration the providers maybe can be better encapsulated and it does not have to
> affect regular microbes. we probably should design to make sure that this is true"

> "I would not add any claims about external things. whatever you install into the host, you trust.
> be it endpoints, external software you give access to. you spend too much time talking about
> things outside of our control."
> "I'd drop that bookkeeping entirely, for each quantity we would have some documentation on the
> core or provider or wherever saying where numbers come from etc. I'd not put this into the model"
> [s] "about the LLM case. what are you saying? however you do it, its 'implementation reported'
> from some endpoint API, and ideally faithfully used for metering."

*(intent)*
**D6 -- Capability identity is name plus version.** To a microbe a capability is exactly its name
and interface version, and a manifest should rarely have to change for it.

> [s] "we should design an interface for capabilities that microbes ideally do not have to change
> manifest too much and not care about where a capability came from and how it is served, i.e.
> name+version probably is a must"

*(answer)*
**D7 -- Session is the normal case.** Single-shot is not a distinct thing -- sugar, at the
realization's API surface; retained state is the default, not opt-in; and a deterministic caller's
sessions are themselves deterministic.

> [s] "lets say session as the normal case, no need to separate, single shot is API syntax sugar"

> [s] "if 'nuking between calls' is expensive, and can be cheated around, I guess 'retain' should
> not be opt-in, but the default"

> [s] "if the caller is itself deterministic, any session it runs is automatically as well"

*(correction)*
**D8 -- Quantities default open, capabilities default closed.** A manifest asks for no quantities
(D36) and consumes greedily what it is given; the operator limits or does not. An omitted bound is
therefore never malformed: it means unbounded. Capabilities are opt-in twice, and one absent from
the manifest is never usable.

This is the intent; **D25 is the algebra that produces it**, filling a hole with the default the
name declares. The two say the same thing at different layers and neither restates the other: this
one says what the user wanted open and closed, that one says what the meet does about it.

> "maybe even clearer: by default, resources are unbounded / bounded by global generous defaults and
> capabilities are fixed. because by default, a manifest does not ask for resources, it takes as
> much quota it gets greedily, the host/operator limits it (or not), but capabilities are all opt-in
> and capabilities not in the manifest never end up being usable in some microbe"

> "I don't see the issue. I might want to run some microbe setting effectively no bounds (except for
> the fixed maximal set of capabilities). that should work"

> "why [...] we even allow stating "unbounded" as a bound"

> "drop defaults. this is convenience cometics, not a real "feature""

*(intent)*
**D9 -- Env is managed input, not authority.** An env var is part of the input interface: the
manifest declares which names may arrive, so a microbe gets no more input than needed -- least
input, beside least privilege -- and values flow at invocation like arguments, from the caller,
un-narrowed. No ambient environment exists; undeclared names never arrive. Anything authority-like
travelling as env is a capability mismodelled.

> [s] "I do NOT want that a microbe sees env by default, env vars should be in the manifest and no
> other env should be possible to retrieve. it should be managed"

> "my feeling is env vars are part of the input interface, and the point of explicitly stating them
> is to ensure a microbe does not get \"more input than needed\" its a bit different from typical
> capabilities in how it behaves"

*(correction)*
**D10 -- Typed functions with effects, two outward faces.** A microbe is a typed function with
effects. The blessed unixoid path -- streaming stdin/stdout/stderr plus an exit code -- exists for
seamless unix integration, and a whole-buffer byte signature is unacceptable since it cannot stream
large inputs. The general case is an object interface in the PowerShell sense, and JSON is the
standard default serialization for interaction with the outside world.

> [s] "NO. I said STREAM. list<u8> means you cannot process large inputs. it should behave ideally
> like a normal stdin/out/err + exit code interface. that would be the blessed unixoid signature.
> rest gets json treatment"

> "consider JSON to be the standard default serialization for interaction with the outside world.
> microbes are typed functions with effects, the blessed special path for stdin/out/err allows
> seamless unix integration, but the general case is closer to \"PowerShell\" object oriented kind
> of interface, i.e. JSON for structured inputs sounds like the most useful interoperable choice for
> outward communication"

*(correction)*
**D18 -- A request is refused, not quietly fixed.** What a parent asks for is granted as asked or
refused, and the refusal says what was wrong. It is never trimmed to fit and never partly ignored.

- Asking for more than the parent holds is refused, not narrowed down. Narrowing it silently hides
  the mistake until the child's first call. *(show-back)*
- A value of the wrong type is refused, not ignored. It is not a narrower grant or a wider one, so
  there is nothing to compare it against.
- **Granting what the spore never asked for is refused**, whether it is a capability the manifest
  does not declare or a bound on a capability the grant does not include. Nobody hands over a thing
  the code cannot request, and nobody limits a thing they are not handing over, so both are worth
  hearing about. One rule covers them: dropping either quietly would leave a mistake unreportable.

> "if capability is dropped owning a quantity, the quantity is too?"
> "mentioning a quantity for a capability that is not granted could be a bug by the caller so I'd
> say, invalid shape, reject early so caller removes the useless bound instead of silent dropping"

> "its a type error. ill shaped stuff is loudly rejected, ALWAYS. if you want, make this a rule.
> should help you resolve issues like that."

> "the issue is modelling to similar cases oppositely we need to make this consistent. no silent
> dropping, granting something that was not asked is an error"

*(intent)*
**D19 -- Refinement is fractal across three layers.** The clean abstract picture first; then the
technical realization within the existing ecosystem of crates and technology; then concrete
subsystems, mechanisms and functions. A ruling binds the layer it names -- not every layer by
default -- and this record file defaults to the model.

Refining is a graph expanding: each layer adds nodes, and the edges into them carry the intent that
was ruled above, so a node on a deeper layer is connected to every desire it has to satisfy. That is
what makes a layered ruling a scope rather than an escape -- intent reaches every node it has an
edge to, and a layer names itself only to say which nodes those are.

> "we separate the abstract model from the technical spec. we refine it like a fractal, starting
> from the clean abstract picture, then tech realization within existing ecosystem of crates and
> technology, and finally refine into concrete subsystems, mechanisms, functions. not all user
> rulings apply to every layer."

*(unrecorded)*
**D23 -- Three core quantities; everything else is a capability's own business.** The incubator's
set is closed: `fuel`, elapsed real time and `memory`, which a run consumes by existing and carries
whatever it was granted. Everything else comes with a capability and is the capability's own
business. A capability declares its spend dimensions or declares none, and the incubator neither
supplies a list nor requires one: whether version control bounds clones or rebases, and whether a
language model bounds calls or tokens, is domain knowledge an incubator does not have. Known
examples are kept as a non-binding list of possibilities, not as a set anything owes.

Nothing is metered by a category that groups unlike costs. A handle is uniform as a *designator* --
unforgeable, naming only what was granted -- and not as a cost, since a socket holds kernel buffers
and a build receipt holds a digest; so whatever issues a handle meters it. Output volume is excluded
on the same test against D10: the outward faces stream, so nothing buffers them whole. *(show-back
for the two exclusions.)*

> "I'd consider call budget for recursion as a separate thing, and leave budget quantities per
> capability as details of the capabilities (a complex provider like for git: should it bound calls
> to git? number of commits? number of rebases? and for LLMS: number of LLM calls, or other calls
> into the LLM provider? etc.) so I'd say its the capabilities business to provide (if at all) some
> budget mechanism for using its interface. the generic meaningful one is microbe recursion bounds
> - total spawned in the subtree, recursion depth, total live in parallel, etc."

> "I would not throw away the non-core quantity ideas and keep the known examples as a
> non-exhaustive and non-binding list of possibilities"

> "is a general abstract "token" even a meaninful concept? a file handle is a different kind of
> thing than a microbe build receipt is a different kind of thing than a granted network socket and
> I don't see how putting them under one pseudo category for metering would make ANY sense"

*(unrecorded)*
**D24 -- A grant's text is its force.** A run may not be granted a bound the path above it does not
allow. A bound a child's grant **states** is held out of the parent for the child's lifetime, so
the child cannot be starved out of what its grant says by a sibling or by the parent itself: a
budget settles its unspent remainder on termination, a ceiling returns its whole hold. A bound the
grant leaves **silent** takes no hold and pools, and the children then compete -- so delegation can
divide what a parent has instead of overcommitting a shared pool, and a parent chooses which per
child. A deadline can be neither held out nor pooled, the parent's clock running while the child's
does, and is otherwise ordinary: its bound is a point in time, a written duration resolved against
the run's start, compared and met like any other. A microbe can read its own bounds and balances and
decide how much to invest in a delegated call, the answer being a promise where a reservation was
taken and a sample where the bound is pooled. *(show-back: holding out against pooling, what a
budget and a ceiling each do with what is left, and the promise/sample pair.)*

> "either we accept "overstatement" and live with the fact that the inner microbe does not know if
> its grant makes sense and its child would not die earlier (bad), or, a microbe needs to know its
> limits, and the runtime should prevent launching obviously overspending grants (and remember, the
> operators initial caps binds the full subtree, the delegation can only redistribute the
> resoucres). then a microbe will either just not limit quantities or will have to check how much it
> has itself (and how much is left, if we can provide this info) and then decide how much to invest
> in delegated calls. this is more of a non-issue with capabilities because they are not "spent"
> this is a pure quantity trackiing problem"

*(answer)*
**D25 -- One algebra; absence is a hole the name fills.** A grant is one partial map over a disjoint
union of names -- a capability naming a restriction, a quantity naming a bound -- with one meet
taken over the union of names after every hole is filled with a default the *name* declares: bottom
for a capability, top for a bound. The two defaults are one principle, that silence never widens:
nothing may pass on authority it does not hold, and nothing may lift a constraint it did not set.
Intersection of capability names is then a theorem rather than a rule, since bottom annihilates
meet; and because top is the identity, a silent ancestor is transparent at any depth, so the
tightest bound anywhere above binds however many generations say nothing.

> "isn't something like absence more or less interpretation of what "None" means? so yes, one
> algebra, but separate semantics of the different cases, if that makes sense. [...] the capability
> algebra is probably something alike a disjoint union over an intersection of constraints per
> capability"

> "if its multiple levels deep, and as you say, e.g. top level parent caps tokens, middle does not
> mention it, child requests 1000, the result is not top, its the cap of the outer parent"

> "not three levels. its an arbitrarily deep tree. operator runs a microbe with some capabilities
> and quantities, the microbe can recursively spawn more microbes (up to recursion limit). no fixed
> depth"

*(correction)*
**D26 -- One set of refusals, with a reason attached.** Every refusal, to anyone, is one of four
words: `denied` -- asked past what it holds; `exhausted` -- a limit could not cover it;
`precondition-failed` -- the arguments were wrong on their own terms; `failed` -- it did not finish
and nothing more can be said. That covers a microbe's call and a parent's request to start a run
alike.

Beside the word comes a reason naming which thing went wrong: the capability, the field, the
quantity, or the handle. `failed` has none where something simply broke, and names **who stopped
it** where somebody did: its parent closed it, or the incubator did. A joiner wants those apart --
one it chose, the other it did not -- and both stay inside what the asker already knows.

A run that **finished badly** is not in this vocabulary at all: a non-zero exit code is a result the
run returned, not a refusal.

The four are fixed, because adding a fifth breaks every caller that handles them all. New detail
goes in the reason instead, where a caller that ignores it is unaffected. A reason only names
something the asker already holds or wrote -- never another run's grant or balance. *(show-back:
which four words, and that they are closed.)*

> "can't we integrate the whole rejection story into the refusal model? also I don't remember ever
> talking about your 7 refusal reasons. why do we need each? and how could the spawn made to fit
> there"

> "can't we make it more informative, like cancelled with reason (which quota was hit?)"

*(correction)*
**D27 -- A limit that is not enforced is not a limit, and the operator is bounded like anyone
else.** An operator that wants a cap on what it admits states a bound in its own grant, holds a
meter for it, and is drawn on by every root run -- admission checks it and refuses `exhausted` as it
would any other. There is no second kind of limit, and `exhausted` is about any bound the asker is
held to, an ancestor's included. This is also what bounds recursion where nothing else does: `runs
spawned` and `live runs` bound depth only where some ancestor wrote a bound, and D8 makes silence
the normal case, so an unmetered tree is bounded by what the operator holds itself to or by nothing
at all.

The conceptual division is section 6's, and it is not about mechanism: a quantity a
run has by **existing**, always boundable, against a **dimension of a capability**, boundable only
where that capability is granted.

> "if we define limits, whats the [...] point if we don't enforce it"

> "I never meant to core limits to be a separate kind of thing in implementation, just
> conceptually separated as "always possible to limit" vs "capability-bound conditional
> quantities""

*(correction)*
**D29 -- One capability, one implementation, and there is no `unavailable`.** Exactly one thing
answers a capability, so nothing has to choose between implementations and no dependency resolution
is needed. **Removing a capability does not kill work**: an operator that wants one gone terminates
the runs whose grants name it first -- the operator stopping a root (D47), its parent closing a
child (D30) -- and then restarts without it (D44). The
invariant that **every grant names only installed capabilities** therefore holds throughout, and two
things follow. The narrowing invariant holds *standing* and not only at admission. And no caller can
reach a capability with nothing to answer it, so the vocabulary has no `unavailable` and neither a
call nor admission has an availability step. That absence rests on the invariant: a model in which a
grant could outlive its capability puts the token back, which D26 makes a compatibility break.

> "why not say you can only uninstall a capability when no running microbe is using it?"

> "unavailable goes. and there's only one provider per capability, otherwise we need some way to
> disambiguate. In general I expect one provider = one capability it serves, so you just pick one.
> [...] I'd say even we assume 1-to-1 between providers and capabilities, so capability foo v3 is
> either builtin the host or some unique provider plugin. I don't want to overengineer dependency
> management right now."

*(correction)*
**D30 -- A microbe is reached through the spawn capability, and a run can be stopped.** Four
operations: `open` spawns a run and returns a handle to it; `start` hands it arguments and returns
at once; `join` waits for started work and takes its result; `close` ends it. **`call` is sugar for
`start` then `join`**, and one-shot is the whole sequence fused -- D7's sugar at the realization's
API surface rather than a second mechanism.

Calling a microbe is an ordinary capability call: there is no second kind of call, no separate name
for its receiving end, and a run's arguments arrive with the call that reaches it.

**`close` stops a run wherever it is**, not only where it yields, and the guest gets no say -- as
with killing a thread or a subprocess. There is no graceful variant and nothing needs one: a
microbe's state dies with its instance, and whatever it did outside went through a capability, which
terminating settles. Having `start` is what makes `close` reachable at all: a parent inside `call`
is making no calls and could close nothing, while a parent that started its child is free to.
*(show-back: the operation names and the sugar are the author's, approved in session)*

> "spawning and calling are API of the SAME capability for me, calling DOES spawn, either one shot
> or session-style"

> [s] "why not have a terminate call on a microbe and do it weirdly by resource starvation?"

> "1. it needs to be interruptable. should not invent anything new if classic
> concurrency/subprocess like idioms would work here 2. there should be a pattern how you call a
> microbe non-blockingly, so we probably need an async and sync version of calls? suggest
> something 3. Failed with reason terminated by parent?"

*(intent)*
**D31 -- A run handle is non-transferable, and a run ends three ways.** The run that spawned another
holds exclusive control of it: the handle `open` returns may be passed to no one, so a sub-microbe
cannot be handed on and cannot outlive its parent. A run ends by **completing**, which is not the
same event as answering one call and is section 11's to define; by its parent's **close**; or by
the **incubator** ending it. A parent's end ends its whole subtree in every case. The handle
confers nothing -- it names a grant edge its holder already has, which is why authority is still
carried by a grant edge and never by a value. A handle may appear as an argument only to the
capability that issued it, and only from the run holding it.

> "who can spawn a microbe can also kill it, like with threads... microbe that spawned another
> microbe has non-transferrable control over the sub-microbe. either the submicrobe returns, is
> killed by the runtime or killed by the caller, it cannot outlive its parent and cannot be passed
> to some other microbe"

*(correction)*
**D35 -- A theorem needs a proof.** A numbered theorem states a **non-trivial consequence** and
argues it from something: an induction over the transitions, a composition along the tree, a guard
without which it would be false. A requirement is not a theorem, a definition is not a theorem, and
neither is anything that holds by wishful thinking. Restating a check -- *this is refused, so
nothing admitted has it* -- is a definition wearing a number. A claim that holds only under an
assumption the model cannot verify states that assumption in the claim.

A proof says what it inducts over, what its base case is, and which cases the step has; a reason to
believe the claim is not one. Every grant names only installed capabilities earns its number (T8):
it composes up the tree by induction over admission, and rests on the set it is relative to standing
still (D44), so it would be false in a model that let one move.

> "well a microbe obvoiusly cannot run if there is a mandatory capability missing, and the grant
> should be issued against what actually exists in the environment, no useless noise with no effect.
> the second yes sounds like a "common-sense" thing"

> "something that holds by wishful thinking is not a theorem, a requirement is not a theorem,
> definitions are not a theorem. a theorem needs a proof, some argumentation of a non trivial
> consequence derived from something"

> "under at least somewhat level of mathematical rigor and not vibe. otherwise theorem is really a
> bad name"

*(correction)*
**D36 -- A manifest asks for capabilities, never for quotas.** A spore names the capabilities it
cannot run without and the ones it can use if present, each with the floors its narrowing fields
need -- all of which admission can check against the grant it was handed. It states **no minimum on
a quantity**: how much `fuel`, time or memory a microbe needs is not knowable for an arbitrary
microbe, so a quantity floor is an unverifiable claim by the least trusted party that admission
would act on by refusing a parent's grant.

A spore that genuinely knows its floor reads its own bounds and balances (D24) and stops on its
first instruction, which puts the claim in the party that holds it rather than in an admission that
cannot check it.

> "how much easier would everything become if we drop the "ask for useful minimum thing" from the
> model? not even sure for an arbitrary microbe if this can be properly estimated"

> "yeah we keep mandatory and optional capability requirements, we just drop quota requirements
> because this is probably absurd"

*(correction)*
**D37 -- The trusted party is the incubator; the host is the machine it runs on.** An **incubator**
is anything that implements this model: it provides the capabilities, enforces the boundaries,
admits and manages microbes, and is the party section 3 argues is the trusted computing base. A
**host** is the machine, possibly virtualized, that an incubator runs on, and nothing else.

How an incubator answers a capability -- itself, or by loading code at install time -- is its own
business and no microbe can observe the difference, so the model names one party and stops. At the
meta level: a plausible way to build one is a provider system where capabilities arrive as WASM
plugins, each serving one capability. That is a remark about construction, not a thing the model
has.

> "my issue with host is that "host" could be the podman container host, which is running the
> microbe core+plugged in providers. if both is called host its ambiguous"

> "I like incubator. So incubator is anything implementing the model and providing the capabilities,
> enforcing boundaries, etc [...] providers as I said being an implementation detail we separate
> from the model, just say on the meta level that this could be a possible way to have pluggable
> capabilities by having a provider system with WASM code that is loaded as plugins"

> "host as we agreed is used as the machine (possibly virtualized) in which the incubator runs,
> nothing else"

> "[...] one capability = one provider [...] provider is the abstract thing, core or plugin, this
> is not part of the model. what we have in the model are capabilities [...] degree of freedom
> of implementation to decide how capability responsibilities are delegated between core and
> providers"

---

*(correction)*
**D43 -- A spend dimension belongs to a capability, not to an operation.** A capability declares
which quantities its calls move; which of its own operations moves which is not modelled. A
narrowing field is the other way about: a demand is read off the **call**, since two calls of one
operation demand different things, and what the arguments mean is the operation's. The restriction
those values are compared against is the one the caller's grant holds for that capability.

> "per capability is enough, its overengineering if we had quantities per granular operation in an
> API surface"

---

*(correction)*
**D44 -- The installed set is fixed; installation is outside the model.** What capabilities an
incubator answers, and what each declares, is settled before it runs and does not change while it
runs: changing it means restarting the incubator. There is no `install` or `uninstall` transition
and no guard on either, and the installed set is the same in every configuration an incubator
reaches. D29's constraint is a rule about deployment -- an operator that wants a capability gone
drains the runs that name it and restarts -- and not a guard the model enforces.

> [p] "there is no transition: install happens outside the model, you restart the
> daemon/whatever"

---

*(answer)*
**D45 -- Admission's reckoning of a spawn is the whole of it.** A spawn spends exactly one
`runs spawned` and takes exactly one `live runs`, and admission charges both itself. It checks that
cost first and the child's stated bounds against the balance the cost leaves, so **a parent can
never promise a child the balance its own spawn is about to consume**, and nothing else may deduct
from that balance between the check and the charge.

> "yes its absurd that you can reserve more for the child than the parent can spend, yes of course
> it should be accounted for that the call itself costs 1 so it should not be able to over spend"

---

*(answer)*
**D46 -- Preferring a check to a promise is an obligation on whoever writes a capability, not a
rule of the model.** Where a restriction could be enforced by `permits` -- by making it something an
operation *demands*, so a call outside it is refused before the operation is dispatched -- a
capability is written
that way, and the implementation-side promise is left for what no check could reach. The model
cannot enforce this and does not try: a capability that declares a restriction `permits` never reads
is well-formed, and nothing proved here stops holding. It is aspired to when writing a capability,
the way a capability confers the use of a credential and never the credential itself (O5).

A **clock** is the case where the check is available: precision stated as a field is enforced only
by the implementation coarsening what it returns, while coarse and fine reads as separate operations
are refused by `permits`. **Filtering an enumeration** is the case where it is not: an operation
that takes no argument offers nothing for a demand to be read off, so what a listing returns under
a narrower grant can only be narrowed by the implementation. That is what O3 is for, and it stays.

> "sounds like a "implementation guideline" on a similar level like "microbes should get no secrets"
> - the model cannot enforce this, but this is something to aspire to when implementing
> capabilities"

---

*(correction)*
**D47 -- A call is a run's act; the operator's acts are not calls.** A **capability call** is a run
naming a capability and one of its operations, carrying arguments, checked before anything moves,
dispatched, and answered with a result or a refusal. Every effect is one
and nothing else is (A1). **All four spawn operations are therefore calls**, since creating a run,
handing it arguments and ending it are each effects; what each dispatches to is one of section 7's
own transitions rather than an implementation, which is why there is nothing in them for a
realization to be trusted about (section 8).

**The operator makes none.** It admits a root and drives one -- starts it, waits on it, stops it --
from outside, by whatever command line or API a realization offers. Those acts reach the incubator
without passing a grant of the operator's own, so no guard on a call governs them. What the
operator may do is bounded instead by the grant it holds, **both halves**: admission checks a root
against its capability half, and its stated bounds open meters every root draws on (D27).

> "define "call" and what it entails. The operator runs microbe from the command line or via API.
> what do you want?"

---

*(correction)*
**D48 -- A grant is fixed at admission, both halves, for the life of the run.** Neither the
capabilities a run holds nor the bounds it was granted change while it lives. Changing what a
microbe may do means **ending it and admitting another**, the way changing what an incubator
answers means restarting it (D44): there is no transition that rewrites a grant, and no guard is
needed to stop one because none exists to be stopped.

T7's second half therefore **derives** rather than assumes: a run's recorded deadline point stays
equal to the meet of the stated bounds along its path because nothing on that path can move. The
same closed transition list carries T4 and T8.

> "how [...] would a bound change mid run? if a bound is granted, the only way to change
> anything is kill the microbe and start again. so NO."

> "well ceilings don't normally move? [...]"

> "do (a) and the whole figure and moving ceiling demolition"

---

*(answer)*
**D49 -- A run occupies a `live runs` unit of its own applicable meter, itself included.** A ceiling
is what a live subtree holds at one instant (section 6), and a subtree includes its root, so
`live runs: k` means **at most k runs live here**, counting the run that states it. The run takes
its unit against the meter applicable to it: its own where its grant states the bound, the nearest
ancestor's where it does not.

Two consequences, both deliberate. A stated bound of **zero is refused** -- a run needs the slot it
occupies. And `live runs: 1` is a run that exists and **cannot spawn**, which is what "at most one
run live here" says.

`live runs: k` therefore reads "at most k live here", never "k besides you": a depth-`k` chain
needs `k`, not `k+1`.

> "counting itself is consistent, unless you have arguments for not doing it"

The off-by-one at a child's boundary is structural: excluding the run from its own ceiling would
not remove it, and would cost the bound its meaning.

> "sounds like the off by one issue. if we said live runs does NOT include the parent this issue
> would go away. is there some opposite downside for that trade?"

> "yes its ok"

---

*(correction)*
**D50 -- What was spent is spent, however the call ended; what never ran is not charged.** A call
refused by a guard costs nothing, because the checks move nothing. A call that was dispatched is
charged exactly what it spent, as it spent it (D53) -- the refusal token plays no part, and a
failed call is not refunded.

The same at admission: a refused `admit` charges no `runs spawned`, and one that creates a run
charges it whether that run lives for an hour or ends at once.

**The reason a call failed cannot enter into this.** `failed` carries no cause by its own rule
(D26), a reason names only what the asker could already learn, and asking an implementation outside
the trust boundary whether a failure was its own fault is a question with a free answer. What bounds
the damage instead is that a spend never exceeds the balance it draws from (G2), so a failing
implementation costs a caller at most what the caller still had.

> "if a spawned microbe was running, the call is charged, if it was prevented from starting
> (preconditions etc) its not. [...] whatever it spent is spent, however it ended"

---

*(answer)*
**D51 -- A capability's quantities move only through a call to it; the ambient three are consumed
passively.** Every capability is reached by calling it, so everything it spends moves when it is
called and at no other time. The three quantities a run has by existing (D23) are the exception
that proves it: nothing is called to burn `fuel` or grow `memory`, and elapsed time passes whether
a run acts or not, so a run moves those directly.

**A run therefore moves a capability's dimension only while that capability answers a call** --
its budget by `spend`, its ceiling by `take` and `release` (D55) -- and never outside one. Section
7 models the move and not the dispatch that makes it, so the two look alike there. **`live runs` is
excepted even then**: a run that released the slot it occupies could spawn its full allowance while
still alive, holding more than its ceiling with every theorem intact -- the guard against releasing
more than you hold says nothing, since it holds exactly one.

> "all capabilities map to calls, the ambient quantities do not and are consumed passively"

---

*(answer)*
**D52 -- A child's stated ceiling is compared against its binding bound less what the holder
permanently occupies of it.** That is one for `live runs` under a run, which holds its own slot for
life (D49), and zero everywhere else -- for `memory`, of which a run holds no permanent unit, and
at the operator, which is no run and holds no slot. What exceeds it can never be granted however
long the asker waits, so it is **`denied`** and not `exhausted`.

**Transient occupancy belongs to the balance check, not this one.** A parent holding six of its
eight has a balance of two, and a child asking eight is `exhausted` -- correctly, the parent being
able to free it. The division is between what can never be granted and what is merely unavailable
now.

**The claim reaches one level.** Where the runs between are silent, each occupies a unit of the same
ancestor's meter and none can die before the requester, so those answer `exhausted` though they can
never succeed. Counting them would make a bound move with the tree, and a bound fixed at admission
(D48) is what T7's second half rests on.

> "isn't it also true of memory? the parent occupies memory while children run. so (c) sounds
> appealing"

> "well ceilings don't normally move?"

---

*(correction)*
**D53 -- A call carries no estimate of what it may spend.** There is no per-call reservation: a
spend is charged against the balance as it happens, and one that would cross the bound is refused.
A caller cannot ration its own budget across its own calls, and does not need to: the bound holds
either way.

Everything that existed for the estimate goes with it: the guard validating one, the guard refusing
a figured dimension at an empty balance, the guard capping a reservation at the balance, and the
reservation step of a call. A call then holds nothing, so `settle` has nothing to return and no
configuration records a call in flight. **D45 stands**: what it rules is the order in which
admission charges and checks, which rests on T1's balance argument and never on an estimate.

> "figure sounds crazy. why not just abort when it hits the cap. its still guessing. it could still
> even lie"

> "drop it, I never asked for it"

---

*(correction)*
**D55 -- A capability declares a budget or a ceiling, and a call to it moves either.** A capability
pairs its calls with spend dimensions of both kinds: a **budget**, drawn down as its code answers a
call, and a **ceiling**, taken and released by that same code. The ceiling is the acquire-and-return
shape -- an open handle, a live connection, a session -- and no budget expresses it, a budget being
consumed and never given back: four connections as a budget is four connections ever, where what is
wanted is four at once.

`take` and `release` reach a capability's ceiling exactly as `spend` reaches its budget, and on the
same terms: section 7 models the move and not the dispatch that makes it. **`live runs` is the one
ceiling a run may not move**, since a run that released its own slot could then spawn its whole
allowance while still alive; it moves at `admit` and `terminate`. A **deadline** remains elapsed
real time's alone, of which a run has one.

**Spawn is where this is already visible.** Its dispatch is the model's own transitions (D47), so
`admit` and `terminate` move its two dimensions and no implementation is trusted for them. Another
capability's ceiling is the same shape with its own code in that place.

> "is there a case where a capability could bring a quantity that is most naturally a ceiling? why
> we have that rule? is it my intent?"

> selected "Drop it: a capability may declare a ceiling" (2026-10-09)

---

*(answer)*
**D56 -- `spawn` narrows along which spores a run may bring into being.** A name set, whose
universe is the set the launch offered. Unstated is top, so a grant naming `spawn` and no field
may name anything it was offered, which is what `--grant spawn` has always meant.

The field was argued away on the ground that what a spawn may bring into being is bounded twice
already -- by the offered set and by what the run itself holds. Neither bounds this. The offered
set is the same for every run in the tree, so it says what *exists* to be spawned; what the run
holds bounds what a child may *reach*, not which image may be *run*. Between them there was no
way to say that a child may spawn `fmt` and not `deploy`, and handing on `spawn` was all or
nothing over the whole offered set. `files` is the same arrangement -- a finite set the launch
offers -- and carries a field for the same reason.

> "you mean narrowing what can be spawned, top being anything ? sure why not narrowing."

---

*(answer)*
**D57 -- A launch refused by a declaration is `precondition-failed`, not `failed`.** A spore whose
own manifest is not satisfied by what was handed over -- a name it does not declare, a required
one nobody supplied, a capability outside its `requires + optional` -- never ran. `failed` means
the implementation cannot decompose why, and here it can: the parent knows what was missing and
could hand it on and try again, which is what the vocabulary is for.

The guest-facing refusal carries the token, so a parent reads the same four words the model
states.

> "2. add the error type"

---

*(answer)*
**D58 -- An image without a manifest is not a microbe, and the design does not answer for one.**
Section 7 contemplated running one under an explicit `--bare` flag with an empty request set. No
such flag exists, and the question it was for -- what a declaration means when there is no
declaration -- is outside scope rather than unbuilt.

> "I don't want to think about how outside-of-microbe stuff interacts with microbe, we only
> support microbes built correctly."

---

*(answer)*
**D59 -- What a granted thing can do, where the operator chose the thing, is the operator's.**
A grant of `llm` names an endpoint, and whatever that endpoint has always on -- server-side
tools, attached MCP servers, retrieval of its own -- comes with it. A grant of `cmd` names host
commands, which run at the host's privilege inside whatever the operator put around the process.
Neither is a hole in the grant; choosing the endpoint, and choosing the container, *are* the
operator's acts of narrowing.

This is a limit on what the model claims, not a gap in it. A rule could not hold anyway: a
provider may enable a tool by default, by account or by model, and a command is a general
interpreter often enough that naming one is not narrowing it. A check against either would read
as a guarantee while being whack-a-mole, and the catalogue's own standard is that a gate which
can be walked around is not a gate.

**`cmd` is the one capability that can defeat the other grants in its own run** -- a run holding
`fs` read-only and a command that writes has write access -- so what it gives up is written out
where an operator granting it will read it.

> "not sure if we should build llm first or some solution for the 'build problem'"

> "microbe is intented to be run in some isolated dev container so maybe yes we should document
> the 'dangers' and move on."

> "I mean, this is something the operator needs to think about, what provider they connect with
> which mcps or whatever always on"

---

*(answer)*
**D60 -- A field's top is a thing the operator already chose.** A narrowing field's universe is
read out of the launch -- the names a spore declares, the files and spores the launch offered,
the directories it mounted -- and never written as a constant into the capability declaring the
field. Top is then the whole of something the operator handed over, so a grant that names a
capability and narrows nothing confers what the operator already signed for and no more.

This is what makes *absence is top* safe without a convention per capability. Whether a capability
is held is the outer map and defaults to **no**; how much of it is held is the inner map and
defaults to **all of what was handed over**. Nothing can surprise an operator with a capability
they did not name, a file they did not offer or a directory they did not mount, and bottom as the
default -- which would make an unnarrowed grant confer nothing and every useful grant spell out
its own universe -- buys no safety this does not already have.

Where the rule is kept the semantics need no help: `env` takes its universe from what a spore
declares, `files` and `spawn` from what the launch offered. Where it is broken the capability has
to carry a hand-written rule instead. `fs` declared its universe as the whole filesystem, which
nobody chose, so a grant narrowing only the readable set granted the writable set over everything,
and the only thing between that and an operator was a convention that both fields are always
written out. One capability broke the rule, and the same capability was the one needing a
convention.

**The universe says what exists; the grant says how much of it is held**, and `fs` is where both
halves of that had to be got right. Its universe is the directories the launch mounts, for the
readable field and the writable one alike. Declaring the *writable* mounts as the writable
field's universe reads better and is the mistake mirrored: a parent handing on `rw` where the
launch mounted `ro` would be told its grant is malformed, which is the word for a value that is
neither narrower nor wider, when what is true is that it asked past what it holds. So the mode
stays authority, in the restriction, and `fs` keeps its own rule that both fields are written
out. This ruling does not delete that rule. It bounds what the rule guards: a silent `write` now
reaches the directories the operator passed rather than the machine.

**A new narrowing field may only subdivide authority the capability already had.** Grant text
written before a field is silent on it and reads its top (R4), so a field whose top admits
something the capability could not do before widens every grant ever written, with no act by
anyone. That is not narrowing wearing a new field; it is a different capability, and it takes a
name of its own that an operator has to grant. Whether a run may spawn an image it built is the
case in hand: nothing derives a spore today, so that cannot arrive as a field on `spawn`.

R4's report is still owed. What it reports is now a widening bounded by what the operator handed
over, which is what makes a report rather than a rejection the proportionate answer.

**What this costs is a field over a capability's own vocabulary**, and the cost is stated rather
than hidden. A clock's resolutions are chosen by nobody -- they are what the capability is -- so
the precision field the spec has wanted since section 14 was written would have its top, the
finest resolution, written into the host. That is the arrangement withdrawn here, and the ruling
withdraws it whole rather than carving an exception nobody can check. Two ways out stay open if
one is ever needed: coarse and fine are two capability names, or the rule reads *a field's top is
what the bare grant already meant*, which covers the launch-sourced case and the vocabulary case
alike and is a thing a reader can judge but a test cannot.

> "we need clear, consistent semantics with no special cases per capability and clear mental model
> what happens. I don't have it. this is a problem we need to fix"

> "maybe it would be safer to make bottom default but this could make usage more verbose, up to
> impractical, so not sure about how we should prevent such issues"

---

*(answer)*
**D61 -- An enumerated value is named, and the catalogue holds only shapes something uses.** A
value in a shape says what it is without its universe beside it. An ordered enum written as an
index into a declared list does not: `2` means whatever is third in that list today, so inserting a
value re-points every grant and every record mentioning one, and a run record stops describing the
run it recorded. The index bought nothing -- the order and the meet are the universe's own
operations and already hold the list -- so where an enumerated shape is wanted, the value carries
its name and the universe ranks it.

The catalogue loses the rows nothing constructs: address set, ordered enum, flag set and precision.
All four declare their universe in the capability's own code, which D60 forbids, and no capability
has ever built one. A shape is cheap to add and the catalogue is an enumerated list with no rule
generating it, so a capability that needs one brings it back designed against its real need --
`fetch` will want an address set, and should get one the operator chooses rather than find the row
standing empty and fill it in.

What remains is a name set, a path prefix set and an ordered scalar.

> "[...] why would you model such "pointers" in the first place?"
