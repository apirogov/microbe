# 1. Thesis

## What this is

> **A microbe is a program that can do nothing except through capabilities it was granted.**

Every grant descends from an operator's: the operator grants a root run, and a run grants anything
it delegates to (section 2).

The claim is about *authority*, not about behaviour. It bounds what a microbe MAY do and says
nothing about which of those things it will do. A grant has two halves -- the capabilities it names,
and a bound on any quantity it chooses to bound -- so authority is named, and metered wherever
someone stated a limit. A quantity nothing states a bound on is unbounded (D8), and a tree nobody
capped is held only by what the operator holds itself to, or by nothing at all (D27).

Two properties follow:

- **Isolation of functionality.** What one microbe *does to* another is exactly what passes through
  a declared interface, so parts do not become entangled and a part can be reasoned about, replaced
  or tested without its neighbours. That no channel beside the declared ones carries an effect is
  section 7's axiom, which this model cannot check and a realization must supply. What a microbe can
  *learn* is a weaker claim and the exclusions below say where it stops.
- **Containment of risk.** What a microbe can *reach* is fixed in advance by its grant, so a bug, a
  compromise or a language model doing something unintended is bounded by what the microbe was given
  rather than by what it attempts. How much it can spend there is bounded only where someone stated
  a bound (D8, D27). Least power is the rule a grant is written under (D1): it confers
  no more than it states, and narrowing it is an operation of the algebra rather than a matter of
  discipline (D3).

The two are not symmetric. Isolation can hold without containment -- grant every capability at its
widest and the parts are still unentangled. Containment cannot hold without isolation: if some
channel beside the declared ones carries an effect, narrowing the declared ones bounds nothing.
## What it is for

Three uses, on equal footing (D2):

- **Typed calls from ordinary Rust projects**, seamless and efficient.
- **Sandboxed fixed-purpose limited-capability tools** that integrate on the host.
- **Micro-harnesses**: small systems assembled from parts, where a language model is one part among
  others.

The third needs one gloss the others do not, because the treatment it rests on is unobvious: a
language model is a *limited-capability function with side effects* -- something called, that may
fail, that costs, and whose reach is exactly the capability its caller holds. So a harness composes
like anything else here: a microbe may call another, a tool is a capability, and access to a
language model is itself a capability an incubator serves.

**No capability, quantity or law in this model is specific to a language model.** Such access is a
capability the way a clock or a socket is a capability, and a microbe holding no such grant is an
ordinary sandboxed program.

## What it must not become

- **Not "grant broadly and supervise".** Prefer determinism and algorithmic solutions wherever they
  suffice and can be formalised in code; a capability granted because supervision will catch misuse
  is a capability granted (D1).
- **Not a way to hand a microbe a secret.** A capability confers the *use* of a credential, never
  the credential itself: the incubator holds it and acts on a microbe's behalf. Nothing
  enforces this and nothing could -- the incubator cannot recognise every kind of secret, and
  deciding what is one is not its job -- so it is a rule for whoever writes a capability, judged
  where every such obligation is judged, by the operator at install. Section 8 records it as O5.
- **Not a general-purpose execution platform.** A microbe declares the capabilities it needs. A
  workload whose capability needs cannot be declared in advance is not a microbe, and widening the
  model until it could be one would cost the claim above.

## Out of scope

The full list, and the authority on it. A later section may scope itself, but the document's
exclusions live only here.

- **Uptime, scheduling fairness and progress guarantees.**
- **Confidentiality between microbes beyond what this model defines.** Two microbes sharing no
  capability exchange no authority through any channel this model defines; they may still share
  balances under a common ancestor, and this model claims nothing about timing channels.
- **Distrusting the incubator.** The incubator is the trusted computing base (section 3). A value
  carried in from outside is trusted because whatever carries it is part of the incubator, which is
  the same claim and not an exception to it.
- **Which grants an operator should make.** Least power supplies the means and does not adjudicate
  minimality; nothing here decides whether a grant is the least that suffices.
- **How any of this is built.** Runtimes, languages, wire formats and crates belong to the
  realization (D19).

