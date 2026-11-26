//! Spawning: a microbe bringing another into being under its own authority.
//!
//! **The load-bearing claim is that a child is a run in its parent's tree**, not a tree of its
//! own. Everything here is really one question asked four ways -- can a parent get more by
//! delegating than it was given? -- because that is the only way delegation can break the
//! sandbox. A child that could hold a capability its parent did not, or spend against meters its
//! parent does not draw on, would make `--grant spawn` a way around every other grant.

use microbe::caps;
use microbe::process::Offers;
use microbe::{Exit, Policy, ProcessRequest, Runtime, SporeOffer, Stdout};

fn runtime() -> Runtime {
    Runtime::new().expect("building the runtime")
}

/// `nursery` spawns what it is told to and reports what came back. Its argument vector is the
/// spore to spawn followed by the capabilities to hand on.
async fn nursery(grant: Policy, args: &[&str], offering: &[&str]) -> (Exit, String) {
    nursery_mounting(grant, args, offering, &[]).await
}

/// The same, for a launch whose policy grants `fs`. The directories have to be **offered** as
/// well as granted: a path field's universe is the mounts the launch has (D60), so a grant over a
/// directory nobody mounted narrows within an empty universe and the launch is refused.
async fn nursery_mounting(
    grant: Policy,
    args: &[&str],
    offering: &[&str],
    dirs: &[&str],
) -> (Exit, String) {
    let rt = runtime();
    let image = rt.load_file(microbe_fixtures::fixture("nursery")).unwrap();
    let spores = offering
        .iter()
        .map(|name| SporeOffer {
            name: (*name).to_string(),
            image: rt.load_file(microbe_fixtures::fixture(name)).unwrap(),
            manifest: None,
            path: microbe_fixtures::fixture(name).to_string_lossy().into_owned(),
        })
        .collect();
    let out = rt
        .run_process(
            &image,
            ProcessRequest {
                args: args.iter().map(|s| (*s).to_string()).collect(),
                policy: grant,
                offers: Offers::default().with(caps::SPORES, spores).with(
                    caps::MOUNTS,
                    dirs.iter()
                        .map(|d| microbe::caps::parse_dir(d).expect("a mount spec"))
                        .collect::<Vec<_>>(),
                ),
                stdout: Stdout::Capture,
                ..Default::default()
            },
        )
        .await
        .expect("the launch itself is not refused");
    let said = out.stdout_utf8().into_owned();
    (out.exit, said)
}

/// Everything `nursery` needs to be heard, and nothing it needs to delegate.
fn speaking() -> Policy {
    Policy::pure().with_stdio().with_args()
}

/// **A microbe holding `spawn` brings another into being and takes its result.** The whole
/// feature in one case: two guests, one tree, the child's output crossing back to its parent.
#[tokio::test]
async fn a_microbe_spawns_another_and_joins_it() {
    let (exit, said) =
        nursery(speaking().granting("spawn"), &["1", "hello", "stdio"], &["hello"]).await;
    assert_eq!(exit, Exit::Ok, "{said}");
    assert!(said.contains("child 1(0) said: hello:"), "{said}");
}

/// **A microbe not granted `spawn` cannot delegate at all.** Creating a run is an effect outside
/// the caller, so it is a capability like any other -- and this is the case that says the four
/// operations are gated rather than merely present.
#[tokio::test]
async fn without_the_capability_a_microbe_cannot_spawn() {
    let (_, said) = nursery(speaking(), &["1", "hello", "stdio"], &["hello"]).await;
    assert!(said.contains("open 1 denied: spawn"), "{said}");
}

/// **A parent cannot hand on what it does not hold.** The one claim delegation lives or dies by:
/// if this failed, `--grant spawn` would be a way around every other grant.
#[tokio::test]
async fn a_parent_cannot_give_a_child_authority_it_does_not_have() {
    // `nursery` holds stdio and args. It does not hold `random`, and tries to hand it on.
    let (_, said) =
        nursery(speaking().granting("spawn"), &["1", "hello", "random"], &["hello"]).await;
    assert!(said.contains("open 1 denied: random"), "{said}");
}

/// A spore nobody offered is not reachable by naming it. Offering is a launch-time decision, the
/// same as a file's, so a guest cannot widen the set by guessing.
#[tokio::test]
async fn a_spore_the_launch_never_offered_cannot_be_named() {
    let (_, said) =
        nursery(speaking().granting("spawn"), &["1", "elsewhere", "stdio"], &["hello"]).await;
    assert!(said.contains("open 1 unknown-spore: elsewhere"), "{said}");
}

/// `nursery` under a bound on how much delegating it may do.
async fn bounded(limits: microbe::Limits, args: &[&str]) -> String {
    let rt = runtime();
    let image = rt.load_file(microbe_fixtures::fixture("nursery")).unwrap();
    let out = rt
        .run_process(
            &image,
            ProcessRequest {
                args: args.iter().map(|s| (*s).to_string()).collect(),
                policy: speaking().granting("spawn"),
                offers: Offers::default().with(
                    caps::SPORES,
                    vec![SporeOffer {
                        name: "hello".into(),
                        image: rt.load_file(microbe_fixtures::fixture("hello")).unwrap(),
                        manifest: None,
                        path: String::new(),
                    }],
                ),
                limits,
                stdout: Stdout::Capture,
                ..Default::default()
            },
        )
        .await
        .expect("the launch itself is not refused");
    out.stdout_utf8().into_owned()
}

/// **A budget for spawning is cumulative and does not come back.** The run is allowed one, makes
/// it, and is refused the second -- which is the whole of why `runs-spawned` is a budget rather
/// than a ceiling: a chain of depth *k* costs *k* spawns however few are alive at once.
#[tokio::test]
async fn a_run_out_of_spawns_cannot_make_another() {
    let limits = microbe::Limits { spawns: Some(1), ..Default::default() };
    let said = bounded(limits, &["2", "hello", "stdio"]).await;
    assert!(said.contains("child 1(0) said: hello:"), "the first one is allowed: {said}");
    assert!(said.contains("open 2 exhausted: spawn.runs-spawned"), "{said}");
}

/// And the same bound at two lets both through, so the refusal above is the budget running out
/// rather than spawning being broken past the first.
#[tokio::test]
async fn a_run_with_budget_for_two_makes_two() {
    let limits = microbe::Limits { spawns: Some(2), ..Default::default() };
    let said = bounded(limits, &["2", "hello", "stdio"]).await;
    assert!(said.contains("child 1(0) said:"), "{said}");
    assert!(said.contains("child 2(0) said:"), "{said}");
}

/// **A ceiling on how many runs are alive at once bounds the tree's width.** `live-runs` counts
/// the parent's own slot (D49), so a run allowed two live runs may hold one child open.
#[tokio::test]
async fn a_run_out_of_live_slots_cannot_hold_another_open() {
    let limits = microbe::Limits { live_runs: Some(2), ..Default::default() };
    let said = bounded(limits, &["2", "hello", "stdio"]).await;
    assert!(said.contains("child 1(0) said:"), "the first fits: {said}");
    assert!(said.contains("open 2 exhausted: spawn.live-runs"), "{said}");
}

/// **A child receives its parent's own narrowing of a capability, never a wider one.**
///
/// The case the whole arrangement rests on, and the one an unnarrowed capability cannot show:
/// `stdio` is held or it is not, so handing it on tells nothing about *how much* was handed on.
/// Here the parent holds `env` narrowed to one name out of two offered, hands `env` on, and the
/// child sees the one name -- not the other, which the launch offered and the parent never held.
#[tokio::test]
async fn a_child_inherits_its_parents_narrowing_and_not_the_whole_offer() {
    let rt = runtime();
    let image = rt.load_file(microbe_fixtures::fixture("nursery")).unwrap();
    let out = rt
        .run_process(
            &image,
            ProcessRequest {
                args: ["1", "env", "env", "stdio"].iter().map(|s| s.to_string()).collect(),
                // Two offered, one held. If a child got the offer rather than the grant, or a
                // capability at its top rather than its parent's restriction, it would see both.
                policy: speaking().granting("spawn").with_env_keys(["HANDED"]),
                offers: Offers::default()
                    .with(
                        caps::VARS,
                        vec![
                            ("HANDED".to_string(), "yes".to_string()),
                            ("WITHHELD".to_string(), "no".to_string()),
                        ],
                    )
                    .with(
                        caps::SPORES,
                        vec![SporeOffer {
                            name: "env".into(),
                            image: rt.load_file(microbe_fixtures::fixture("env")).unwrap(),
                            manifest: None,
                            path: String::new(),
                        }],
                    ),
                stdout: Stdout::Capture,
                ..Default::default()
            },
        )
        .await
        .expect("the launch itself is not refused");

    let said = out.stdout_utf8().into_owned();
    assert!(said.contains("HANDED=yes"), "the child never got what its parent held: {said}");
    assert!(!said.contains("WITHHELD"), "the child got what its parent did not hold: {said}");
}

/// **A parent narrows within what it holds, not merely whole capabilities.** The child is given
/// one of the two names its parent was granted, in the spelling an operator would use -- so the
/// narrowing algebra and the grant syntax are the same on this edge as on the operator's.
#[tokio::test]
async fn a_parent_narrows_a_capability_within_what_it_holds() {
    let rt = runtime();
    let image = rt.load_file(microbe_fixtures::fixture("nursery")).unwrap();
    let out = rt
        .run_process(
            &image,
            ProcessRequest {
                // `env=HANDED`: one of the two the parent itself holds.
                args: ["1", "env", "env=HANDED", "stdio"].iter().map(|s| s.to_string()).collect(),

                policy: speaking().granting("spawn").with_env_keys(["HANDED", "ALSO"]),
                offers: Offers::default()
                    .with(
                        caps::VARS,
                        vec![
                            ("HANDED".to_string(), "yes".to_string()),
                            ("ALSO".to_string(), "also".to_string()),
                        ],
                    )
                    .with(
                        caps::SPORES,
                        vec![SporeOffer {
                            name: "env".into(),
                            image: rt.load_file(microbe_fixtures::fixture("env")).unwrap(),
                            manifest: None,
                            path: String::new(),
                        }],
                    ),
                stdout: Stdout::Capture,
                ..Default::default()
            },
        )
        .await
        .expect("the launch itself is not refused");

    let said = out.stdout_utf8().into_owned();
    assert!(said.contains("HANDED=yes"), "the child never got the name it was handed: {said}");
    assert!(
        !said.contains("ALSO"),
        "the child got a name its parent held but did not hand on: {said}"
    );
}

/// **A parent restricts a bind mount further, and the child is held to it.** The case this edge
/// exists for: a run granted a directory read-write hands its child the same directory
/// read-only, and the child's write is refused while its read goes on working.
///
/// What makes it evidence rather than a restatement: the parent's own grant is unchanged
/// between the two halves. Only the token it hands on differs, so a host that passed its whole
/// restriction down regardless -- which is what this edge used to do -- fails the second half.
#[tokio::test]
async fn a_parent_restricts_a_bind_mount_further_and_the_child_is_held_to_it() {
    let work = tempfile::tempdir().expect("a temporary directory");
    std::fs::write(work.path().join("there.txt"), "already here").unwrap();
    let host = work.path().display().to_string();
    let guest = format!("/{}", work.path().file_name().unwrap().to_string_lossy());
    let rw = format!("{host}:rw");

    // What the parent holds, both times: the directory, read-write.
    let grant = || speaking().granting("spawn").granting_with("fs", &[&rw]);
    let mounts = || vec![microbe::caps::parse_dir(&rw).unwrap()];
    let wrote = format!("{guest}/new.txt");

    let spawning = |hand_on: String, mounts: Vec<microbe::Mount>, verb: Vec<String>| async {
        let rt = runtime();
        let image = rt.load_file(microbe_fixtures::fixture("nursery")).unwrap();
        let mut args: Vec<String> = [
            "1".to_string(),
            "dir".to_string(),
            hand_on,
            "stdio".to_string(),
            "args".to_string(),
            "--".to_string(),
        ]
        .to_vec();
        args.extend(verb);
        let out = rt
            .run_process(
                &image,
                ProcessRequest {
                    args,

                    policy: grant(),
                    offers: Offers::default().with(caps::MOUNTS, mounts).with(
                        caps::SPORES,
                        vec![SporeOffer {
                            name: "dir".into(),
                            image: rt.load_file(microbe_fixtures::fixture("dir")).unwrap(),
                            manifest: None,
                            path: String::new(),
                        }],
                    ),
                    stdout: Stdout::Capture,
                    ..Default::default()
                },
            )
            .await
            .expect("the launch itself is not refused");
        out.stdout_utf8().into_owned()
    };

    // Handed on read-only: the child reads what is there and cannot write beside it.
    let read = vec!["read".to_string(), format!("{guest}/there.txt")];
    let said = spawning(format!("fs={host}:ro"), mounts(), read.clone()).await;
    assert!(
        said.contains("ok: already here"),
        "the child could not read what it was handed: {said}"
    );

    let write = vec!["write".to_string(), wrote.clone(), "nope".to_string()];
    let said = spawning(format!("fs={host}:ro"), mounts(), write.clone()).await;
    assert!(said.contains("denied: access"), "a read-only child wrote: {said}");
    assert!(!work.path().join("new.txt").exists(), "a read-only child wrote: the file is there");

    // The control: the same parent, handing the capability on whole, writes.
    let said = spawning("fs".to_string(), mounts(), write).await;
    assert!(
        said.contains("ok: written"),
        "handed on whole, the child still could not write: {said}"
    );
    assert!(work.path().join("new.txt").exists(), "it said it wrote and did not");
}

/// **A narrowing wider than the parent's own is refused.** The other half of the same claim:
/// narrowing may only narrow, so a parent granted a directory read-only cannot hand it on
/// read-write.
///
/// The first case is the control, and the pair is the evidence: without it, a host that refused
/// every `fs` token it was handed would pass the second case while narrowing nothing.
#[tokio::test]
async fn a_narrowing_wider_than_the_parents_own_is_refused() {
    let dir = std::env::temp_dir();
    let held = format!("{}:ro", dir.display());
    let same = format!("fs={}:ro", dir.display());
    let wider = format!("fs={}:rw", dir.display());

    let grant = || speaking().granting("spawn").granting_with("fs", &[&held]);

    let (_, said) =
        nursery_mounting(grant(), &["1", "hello", &same, "stdio"], &["hello"], &[&held]).await;
    assert!(said.contains("child 1(0) said: hello:"), "an equal narrowing was refused: {said}");

    let (_, said) =
        nursery_mounting(grant(), &["1", "hello", &wider, "stdio"], &["hello"], &[&held]).await;
    assert!(said.contains("open 1 denied: fs"), "{said}");
}

/// A path the parent holds nothing of is refused the same way, and **a path the launch never
/// mounted is refused in the other way** -- which is the distinction section 5 draws and D60 put
/// a second case on.
///
/// The launch mounts two directories and grants one. Handing on the other is asking past what
/// this run holds, which is `denied`. Handing on `/` is not: since D60 the field's universe is
/// the directories this launch mounts, so `/` is not a value of the field at all, and a grant
/// carrying one is malformed before anything compares it (section 4). That is the same answer
/// `files` already gives for a name nobody offered.
#[tokio::test]
async fn a_narrowing_outside_what_the_parent_holds_is_refused() {
    let work = tempfile::tempdir().expect("a temporary directory");
    let (held, other) = (work.path().join("held"), work.path().join("other"));
    std::fs::create_dir(&held).and_then(|()| std::fs::create_dir(&other)).expect("two mounts");
    let (held, other) = (format!("{}:ro", held.display()), format!("{}:ro", other.display()));

    // Mounted but not granted: the run holds nothing of it, so handing it on asks past itself.
    let (_, said) = nursery_mounting(
        speaking().granting("spawn").granting_with("fs", &[&held]),
        &["1", "hello", &format!("fs={other}"), "stdio"],
        &["hello"],
        &[&held, &other],
    )
    .await;
    assert!(said.contains("open 1 denied: fs"), "{said}");

    // Never mounted at all: not a value of the field, so not a grant to be narrower or wider.
    let (_, said) = nursery_mounting(
        speaking().granting("spawn").granting_with("fs", &[&held]),
        &["1", "hello", "fs=/:ro", "stdio"],
        &["hello"],
        &[&held, &other],
    )
    .await;
    assert!(said.contains("open 1 precondition-failed: fs.read"), "{said}");
}

/// **A child is running from `start`, not from `join`.** The claim everywhere else in this file
/// cannot reach: a parent that joins what it starts cannot tell a child that began at `start`
/// from one the host ran inside `join`, because both produce the same result at the same moment.
///
/// `orphan` never joins. It starts its child and then watches the directory both of them hold,
/// so what is observed is the child making progress while its parent is the one with the floor.
#[tokio::test]
async fn a_child_runs_from_start_rather_than_from_join() {
    let work = tempfile::tempdir().expect("a temporary directory");
    let rw = format!("{}:rw", work.path().display());
    let guest = format!("/{}", work.path().file_name().unwrap().to_string_lossy());
    let made = format!("{guest}/made.txt");

    let rt = runtime();
    let image = rt.load_file(microbe_fixtures::fixture("orphan")).unwrap();
    let out = rt
        .run_process(
            &image,
            ProcessRequest {
                args: ["dir", &made, "fs", "stdio", "args"].iter().map(|s| s.to_string()).collect(),

                policy: speaking().granting("spawn").granting_with("fs", &[&rw]),
                offers: Offers::default()
                    .with(caps::MOUNTS, vec![microbe::caps::mount_from(&rw).unwrap()])
                    .with(
                        caps::SPORES,
                        vec![SporeOffer {
                            name: "dir".into(),
                            image: rt.load_file(microbe_fixtures::fixture("dir")).unwrap(),
                            manifest: None,
                            path: String::new(),
                        }],
                    ),
                stdout: Stdout::Capture,
                ..Default::default()
            },
        )
        .await
        .expect("the launch itself is not refused");

    let said = out.stdout_utf8().into_owned();
    assert!(said.contains("it ran without being joined"), "{said}");
    assert!(work.path().join("made.txt").exists(), "it said it ran and left nothing behind");
}

/// A nursery that is offered *itself*, so a test can build a chain rather than a fan.
///
/// **Depth is where the shared tree earns its keep.** One level down, a copy of the tree and a
/// view of it behave alike for everything but memory; two levels down, every claim about a
/// subtree -- a budget spent across it, a ceiling counting every level, a restriction narrowing
/// as it descends -- is a claim about something no depth-1 case can reach.
async fn chain(grant: Policy, limits: microbe::Limits, args: &[&str]) -> String {
    let rt = runtime();
    let image = rt.load_file(microbe_fixtures::fixture("nursery")).unwrap();
    let spores = ["nursery", "hello", "hog", "dir"]
        .iter()
        .map(|name| SporeOffer {
            name: (*name).to_string(),
            image: rt.load_file(microbe_fixtures::fixture(name)).unwrap(),
            manifest: None,
            path: String::new(),
        })
        .collect();
    let out = rt
        .run_process(
            &image,
            ProcessRequest {
                args: args.iter().map(|s| (*s).to_string()).collect(),
                policy: grant,
                offers: Offers::default().with(caps::SPORES, spores),
                limits,
                stdout: Stdout::Capture,
                ..Default::default()
            },
        )
        .await
        .expect("the launch itself is not refused");
    out.stdout_utf8().into_owned()
}

/// **A spawn budget is spent across the whole subtree, not per run.** The root is given one
/// spawn and uses it on a child; the child -- which has a budget of its own written nowhere --
/// is refused, because the only budget either of them draws on is the one the launch stated.
///
/// A budget held per run would let a chain of depth *k* spend *k* times what was granted once,
/// which is the escape `runs-spawned` exists to close.
#[tokio::test]
async fn a_spawn_budget_is_spent_across_the_whole_subtree() {
    let limits = microbe::Limits { spawns: Some(1), ..Default::default() };
    let said = chain(
        speaking().granting("spawn"),
        limits,
        &["1", "nursery", "spawn", "stdio", "args", "--", "1", "hello", "stdio"],
    )
    .await;
    assert!(
        said.contains("open 1 exhausted: spawn.runs-spawned"),
        "the grandchild was spawned on a budget the root had already spent: {said}"
    );
}

/// And raising the budget to two lets the grandchild through, so the refusal above is the
/// budget running out rather than depth being refused outright.
#[tokio::test]
async fn a_subtree_with_budget_for_two_reaches_depth_two() {
    let limits = microbe::Limits { spawns: Some(2), ..Default::default() };
    let said = chain(
        speaking().granting("spawn"),
        limits,
        &["1", "nursery", "spawn", "stdio", "args", "--", "1", "hello", "stdio"],
    )
    .await;
    assert!(said.contains("child 1(0) said: child 1(0) said: hello:"), "{said}");
}

/// **A ceiling on live runs is what bounds depth**, there being no depth quantity: every run in
/// a chain holds its own slot for life (D49), so a chain of *k* needs *k* slots. At three the
/// root, its child and its grandchild all fit; at two the grandchild does not.
#[tokio::test]
async fn live_runs_bounds_the_depth_of_a_chain() {
    let args = ["1", "nursery", "spawn", "stdio", "args", "--", "1", "hello", "stdio"];

    let room = microbe::Limits { live_runs: Some(3), ..Default::default() };
    let said = chain(speaking().granting("spawn"), room, &args).await;
    assert!(said.contains("child 1(0) said: child 1(0) said: hello:"), "three slots fit: {said}");

    let tight = microbe::Limits { live_runs: Some(2), ..Default::default() };
    let said = chain(speaking().granting("spawn"), tight, &args).await;
    assert!(
        said.contains("open 1 exhausted: spawn.live-runs"),
        "a third level fitted in two slots: {said}"
    );
}

/// A three-level run: this run, a `nursery` holding what `middle` grants it, and a `dir` under
/// that doing `verb` with what `hands_down` grants it.
async fn three_levels(
    work: &std::path::Path,
    middle: &str,
    hands_down: &str,
    verb: &[&str],
) -> String {
    let rw = format!("{}:rw", work.display());
    let rt = runtime();
    let image = rt.load_file(microbe_fixtures::fixture("nursery")).unwrap();
    let spores = ["nursery", "dir"]
        .iter()
        .map(|name| SporeOffer {
            name: (*name).to_string(),
            image: rt.load_file(microbe_fixtures::fixture(name)).unwrap(),
            manifest: None,
            path: String::new(),
        })
        .collect();
    let mut args: Vec<String> = [
        "1", "nursery", "spawn", "stdio", "args", middle, "--", "1", "dir", hands_down, "stdio",
        "args", "--",
    ]
    .iter()
    .map(|s| (*s).to_string())
    .collect();
    args.extend(verb.iter().map(|s| (*s).to_string()));

    let out = rt
        .run_process(
            &image,
            ProcessRequest {
                args,

                policy: speaking().granting("spawn").granting_with("fs", &[&rw]),
                offers: Offers::default()
                    .with(caps::MOUNTS, vec![microbe::caps::mount_from(&rw).unwrap()])
                    .with(caps::SPORES, spores),
                stdout: Stdout::Capture,
                ..Default::default()
            },
        )
        .await
        .expect("the launch itself is not refused");
    out.stdout_utf8().into_owned()
}

/// **A restriction narrows as it descends, and a run may hand on only what it holds -- which at
/// depth two means what its *parent* gave it, not what the root has.**
///
/// This is the case a depth-1 suite cannot reach. A host that checked a hand-on against the root
/// run's grant rather than the handing run's would pass every other test in this file while
/// letting a subtree recover authority its parent had already given up.
#[tokio::test]
async fn a_narrowing_cannot_be_widened_again_further_down() {
    let work = tempfile::tempdir().expect("a temporary directory");
    let host = work.path().display().to_string();
    let guest = format!("/{}", work.path().file_name().unwrap().to_string_lossy());
    let made = format!("{guest}/new.txt");
    let write = ["write", made.as_str(), "yes"];

    // Control: read-write all the way down, and the write lands two levels below the grant.
    let said =
        three_levels(work.path(), &format!("fs={host}:rw"), &format!("fs={host}:rw"), &write).await;
    assert!(said.contains("ok: written"), "read-write did not reach depth two: {said}");
    assert!(work.path().join("new.txt").exists(), "it said it wrote and did not");
    std::fs::remove_file(work.path().join("new.txt")).unwrap();

    // The claim: the middle run holds read-only and asks read-write on the way down. Refused by
    // what IT holds -- the root's read-write is not reachable from there.
    let said =
        three_levels(work.path(), &format!("fs={host}:ro"), &format!("fs={host}:rw"), &write).await;
    assert!(
        said.contains("open 1 denied: fs"),
        "a grandchild recovered its parent's lost authority: {said}"
    );
    assert!(!work.path().join("new.txt").exists(), "{said}");

    // And read-only that descends honestly is enforced at the bottom by the sandbox itself.
    let said =
        three_levels(work.path(), &format!("fs={host}:ro"), &format!("fs={host}:ro"), &write).await;
    assert!(said.contains("denied: access"), "a read-only grandchild wrote: {said}");
    assert!(!work.path().join("new.txt").exists(), "{said}");
}

/// **The memory pool reaches the whole subtree, not one level of it.** Two hogs two levels down
/// draw on the ceiling the launch stated, so the second gets what the first left.
///
/// The depth-1 version of this is `two_children_share_one_memory_pool`. This is the one that
/// says the rule is "the nearest ancestor that states a bound" rather than "my parent".
#[tokio::test]
async fn a_grandchild_draws_on_the_root_memory_pool() {
    let limits = microbe::Limits { memory: 48 << 20, spawns: Some(3), ..Default::default() };
    let said = chain(
        speaking().granting("spawn"),
        limits,
        &["1", "nursery", "spawn", "stdio", "args", "--", "2", "hog", "stdio"],
    )
    .await;

    let (first, second) =
        said.split_once("child 2(").unwrap_or_else(|| panic!("two grandchildren: {said}"));
    let (first, second) = (most_allocated(first), most_allocated(second));
    assert!(first > 0, "the first grandchild grew nothing: {said}");
    assert!(
        second < first,
        "the second grandchild got {second} MiB against the first's {first}, so a subtree two \
         levels down was handed the ceiling afresh: {said}"
    );
}

/// **The audit of a delegating run is the audit of its subtree.** A record that stopped at the
/// first `spawn` would describe the run in the tree that did the least -- for a parent whose
/// whole job is to hand work down, it would say what was handed on and never what was done with
/// it.
///
/// Each entry says which spores it happened inside, and the chain composes: a grandchild's
/// checks arrive naming its own spore, and its parent prefixes its own on the way up.
#[tokio::test]
async fn a_record_carries_the_decisions_of_the_whole_subtree() {
    let rt = runtime();
    let image = rt.load_file(microbe_fixtures::fixture("nursery")).unwrap();
    let spores = ["nursery", "hello"]
        .iter()
        .map(|name| SporeOffer {
            name: (*name).to_string(),
            image: rt.load_file(microbe_fixtures::fixture(name)).unwrap(),
            manifest: None,
            path: String::new(),
        })
        .collect();
    let out = rt
        .run_process(
            &image,
            ProcessRequest {
                args: ["1", "nursery", "spawn", "stdio", "args", "--", "1", "hello", "stdio"]
                    .iter()
                    .map(|s| s.to_string())
                    .collect(),
                policy: speaking().granting("spawn"),
                offers: Offers::default().with(caps::SPORES, spores),
                stdout: Stdout::Capture,
                ..Default::default()
            },
        )
        .await
        .expect("the launch itself is not refused");

    let within = |e: &microbe::policy::AuditEntry| e.within.join("/");
    let seen: Vec<String> = out.audit.iter().map(within).collect();

    assert!(seen.iter().any(|w| w.is_empty()), "this run's own checks are missing: {seen:?}");
    assert!(
        seen.iter().any(|w| w == "nursery"),
        "the child's checks never reached the record: {seen:?}"
    );
    assert!(
        seen.iter().any(|w| w == "nursery/hello"),
        "the grandchild's checks never reached the record: {seen:?}"
    );

    // And the spawn decisions themselves are attributed to the run that made them.
    let spawned: Vec<(String, String)> = out
        .audit
        .iter()
        .filter(|e| e.cap.name == "spawn")
        .map(|e| (within(e), e.cap.subject.clone().unwrap_or_default()))
        .collect();
    assert_eq!(
        spawned,
        vec![(String::new(), "nursery".into()), ("nursery".into(), "hello".into())],
        "a spawn was attributed to the wrong run"
    );
}

/// The largest `allocated N MiB` a `hog` reported in this slice of output.
fn most_allocated(said: &str) -> u64 {
    said.lines()
        .filter_map(|l| l.trim().strip_prefix("allocated "))
        .filter_map(|l| l.strip_suffix(" MiB"))
        .filter_map(|n| n.parse::<u64>().ok())
        .max()
        .unwrap_or(0)
}

/// **A subtree shares one memory pool, so delegating does not multiply what a run was given.**
///
/// This is the claim the whole arrangement exists for, and the only case that can see it. Two
/// children, both held open, both growing memory until they are refused: the first takes most of
/// the pool and the second finds it already taken. Were a child given a tree of its own -- or
/// even its parent's ceiling afresh -- the second would get as much as the first, and a microbe
/// could have any amount of memory it liked by spawning for it.
#[tokio::test]
async fn two_children_share_one_memory_pool_rather_than_each_getting_the_bound() {
    let rt = runtime();
    let image = rt.load_file(microbe_fixtures::fixture("nursery")).unwrap();
    let out = rt
        .run_process(
            &image,
            ProcessRequest {
                args: ["2", "hog", "stdio"].iter().map(|s| s.to_string()).collect(),
                policy: speaking().granting("spawn"),
                offers: Offers::default().with(
                    caps::SPORES,
                    vec![SporeOffer {
                        name: "hog".into(),
                        image: rt.load_file(microbe_fixtures::fixture("hog")).unwrap(),
                        manifest: None,
                        path: String::new(),
                    }],
                ),
                limits: microbe::Limits { memory: 48 << 20, ..Default::default() },
                stdout: Stdout::Capture,
                ..Default::default()
            },
        )
        .await
        .expect("the launch itself is not refused");

    let said = out.stdout_utf8().into_owned();
    let (first, second) =
        said.split_once("child 2(").unwrap_or_else(|| panic!("two children: {said}"));
    let (first, second) = (most_allocated(first), most_allocated(second));

    assert!(first > 0, "the first child grew nothing, so there is no pool to share: {said}");
    assert!(
        second < first,
        "the second child got {second} MiB against the first's {first}, so each was given the \
         ceiling afresh rather than drawing on one pool: {said}"
    );
}

/// **A spawn is audited like every other decision.** Section 8a's claim is that the host does
/// the same things to every capability in the registry and has no way to say *except this one*
/// -- and spawn was that exception, because it is the one capability decided while the run is
/// going rather than against something the launch wrote down. An operator reading a trace saw a
/// run reach nothing and did not learn it had brought another run into being.
#[tokio::test]
async fn a_spawn_is_written_into_the_audit_whichever_way_it_went() {
    let rt = runtime();
    let image = rt.load_file(microbe_fixtures::fixture("nursery")).unwrap();
    let offer = || SporeOffer {
        name: "hello".into(),
        image: rt.load_file(microbe_fixtures::fixture("hello")).unwrap(),
        manifest: None,
        path: String::new(),
    };
    let request = |policy: Policy| ProcessRequest {
        args: ["1", "hello", "stdio"].iter().map(|s| s.to_string()).collect(),
        policy,
        offers: Offers::default().with(caps::SPORES, vec![offer()]),
        stdout: Stdout::Capture,
        ..Default::default()
    };

    let allowed = rt.run_process(&image, request(speaking().granting("spawn"))).await.unwrap();
    let row = allowed
        .audit
        .iter()
        .find(|e| e.cap.is("spawn"))
        .expect("a spawn that happened is in the audit");
    assert_eq!(row.verdict, microbe::policy::Verdict::Allow, "{row:?}");
    // By the name the guest asked for and the operator offered, not by a path: a trace says what
    // was decided, in the words the decision was made in.
    assert_eq!(row.cap.render(), "spawn hello");

    let refused = rt.run_process(&image, request(speaking())).await.unwrap();
    let row = refused
        .audit
        .iter()
        .find(|e| e.cap.is("spawn"))
        .expect("a spawn that was refused is in the audit too");
    assert_eq!(row.verdict, microbe::policy::Verdict::Deny, "{row:?}");
}

/// A spore nobody offered is a refusal like any other, and is audited as one -- otherwise the
/// one spawn an operator most wants to see is the one that leaves no trace.
#[tokio::test]
async fn naming_an_unoffered_spore_is_audited() {
    let rt = runtime();
    let image = rt.load_file(microbe_fixtures::fixture("nursery")).unwrap();
    let out = rt
        .run_process(
            &image,
            ProcessRequest {
                args: ["1", "elsewhere", "stdio"].iter().map(|s| s.to_string()).collect(),
                policy: speaking().granting("spawn"),
                offers: Offers::default().with(caps::SPORES, Vec::new()),
                stdout: Stdout::Capture,
                ..Default::default()
            },
        )
        .await
        .unwrap();
    let row = out.audit.iter().find(|e| e.cap.is("spawn")).expect("audited");
    assert_eq!(row.verdict, microbe::policy::Verdict::Deny, "{row:?}");
    assert_eq!(row.cap.render(), "spawn elsewhere");
}

/// A spore offered with a declaration of its own, as a launch that carried manifests would.
async fn declaring(grant: Policy, args: &[&str], toml: &str) -> String {
    let rt = runtime();
    let image = rt.load_file(microbe_fixtures::fixture("nursery")).unwrap();
    let out = rt
        .run_process(
            &image,
            ProcessRequest {
                args: args.iter().map(|s| (*s).to_string()).collect(),
                policy: grant,
                offers: Offers::default().with(
                    caps::SPORES,
                    vec![SporeOffer {
                        name: "hello".into(),
                        image: rt.load_file(microbe_fixtures::fixture("hello")).unwrap(),
                        manifest: Some(
                            microbe::Manifest::from_toml(toml)
                                .expect("the fixture manifest parses"),
                        ),
                        path: String::new(),
                    }],
                ),
                stdout: Stdout::Capture,
                ..Default::default()
            },
        )
        .await
        .expect("the launch itself is not refused");
    out.stdout_utf8().into_owned()
}

/// **A child is held to its own declaration, exactly as a root run is.** A capability the spore
/// marks required and the parent does not hand on refuses the spawn.
///
/// Until now every spore in this file was offered with no manifest at all, which makes the
/// granted set the declared set and puts both halves of the check out of reach. A spawn that
/// skipped the declaration would be the one way into the sandbox that reads nobody's.
#[tokio::test]
async fn a_spore_that_requires_a_capability_is_not_spawned_without_it() {
    const NEEDS_STDIO: &str = r#"
        [microbe]
        name = "hello"
        version = "0.1.0"
        [requests.capabilities]
        stdio = { required = true }
    "#;

    // Handed on: the parent holds `stdio` and passes it, so the requirement is met.
    let said = declaring(speaking().granting("spawn"), &["1", "hello", "stdio"], NEEDS_STDIO).await;
    assert!(
        said.contains("child 1(0) said: hello:"),
        "a met requirement refused the spawn: {said}"
    );

    // Withheld: the parent hands on nothing, and the spore cannot run without `stdio`.
    //
    // Nothing rather than something else on purpose. Handing on a capability the manifest does
    // not declare is refused by D18 *first*, so it would mask the requirement this case is for
    // -- both are refusals, and only one of them is the one under test.
    //
    // `precondition-failed` and not `denied`: the parent is not asking past what it holds -- it
    // holds `stdio` -- it is handing over something the spore's own declaration cannot be
    // satisfied by. The model's admission table puts this class there, and `refusal_of` used to
    // flatten every non-`exhausted` token to `denied` on the way to the guest.
    let said = declaring(speaking().granting("spawn"), &["1", "hello"], NEEDS_STDIO).await;
    assert!(
        said.contains("open 1 precondition-failed: stdio"),
        "a required capability went unchecked: {said}"
    );
}

/// **And handing a child what it never asked for is refused, not taken quietly** (D18) -- the
/// other half of the same declaration, at the delegation edge.
#[tokio::test]
async fn a_spore_cannot_be_handed_a_capability_its_manifest_never_declares() {
    const ONLY_STDIO: &str = r#"
        [microbe]
        name = "hello"
        version = "0.1.0"
        [requests.capabilities]
        stdio = {}
    "#;

    let grant = speaking().granting("spawn").granting("random");
    let said = declaring(grant, &["1", "hello", "stdio", "random"], ONLY_STDIO).await;
    assert!(
        said.contains("open 1 precondition-failed: random"),
        "a child was handed authority its declaration never asked for: {said}"
    );
}

/// **A child is held to its own manifest, and a declaration it does not satisfy is
/// `precondition-failed` rather than `failed`.**
///
/// Two defects met here. The `Child` was built with `manifest: None` while the offer's manifest
/// sat two statements above being used for the capability declaration alone -- so a child's
/// `requires` was checked and the env half of its declaration was not. Measured before the fix:
/// a child read a name its image never declared, and a child whose manifest required a name
/// nobody supplied ran anyway.
///
/// And the refusal that then arrives is not `failed`. `failed` means the implementation cannot
/// decompose why; here it can, the child never ran, and the parent could hand on the missing
/// variable and try again -- which is what the vocabulary is for.
#[tokio::test]
async fn a_child_whose_manifest_is_not_satisfied_is_refused_before_it_runs() {
    use microbe::manifest::Manifest;

    const NEEDS: &str = r#"
[microbe]
name    = "hello"
version = "0.1.0"

[requests.capabilities]
stdio = { required = true }
env = { required = true }

[requests.env]
NEEDED = { required = true }
"#;

    let rt = runtime();
    let image = rt.load_file(microbe_fixtures::fixture("nursery")).unwrap();
    let spores = vec![SporeOffer {
        name: "hello".into(),
        image: rt.load_file(microbe_fixtures::fixture("hello")).unwrap(),
        manifest: Some(Manifest::from_toml(NEEDS).expect("the spore manifest parses")),
        path: microbe_fixtures::fixture("hello").to_string_lossy().into_owned(),
    }];

    let out = rt
        .run_process(
            &image,
            ProcessRequest {
                // `env` is handed on, so the child reaches the env check rather than being
                // stopped earlier by the capability its manifest requires being withheld.
                args: vec!["1".into(), "hello".into(), "stdio".into(), "env".into()],
                policy: Policy::pure()
                    .with_stdio()
                    .with_args()
                    .granting(caps::SPAWN)
                    .granting(caps::ENV),
                offers: Offers::default().with(caps::SPORES, spores),
                stdout: Stdout::Capture,
                ..Default::default()
            },
        )
        .await
        .expect("the parent itself runs");

    let said = out.stdout_utf8().into_owned();
    assert!(
        said.contains("precondition-failed"),
        "a child whose manifest demands NEEDED, which nobody supplied, was not refused for \
         that reason: {said}"
    );
    assert!(said.contains("NEEDED"), "the refusal does not name what was missing: {said}");
}

/// **`spawn` narrows along which spores a run may bring into being.**
///
/// The field did not exist, on the argument that the offered set bounds this already. It does
/// not: the offered set is the same for every run in the tree, so it says what *exists* to be
/// spawned and not which of them a given run may name. Between it and what the run holds there
/// was no way to say "this one may spawn `hello` and not `chatter`", and handing on `spawn` was
/// all or nothing over the whole offered set.
///
/// Unnarrowed is top, so `--grant spawn` on its own still means every name the launch offered --
/// which the case below holds as its control.
#[tokio::test]
async fn a_grant_can_name_which_spores_a_run_may_spawn() {
    let both = ["hello", "chatter"];

    // The control: granted plainly, either may be spawned.
    let open = nursery(speaking().granting(caps::SPAWN), &["1", "hello", "stdio"], &both).await;
    assert!(open.1.contains("child 1(0) said: hello:"), "{}", open.1);

    // Narrowed to `hello`: the one it names runs.
    let narrowed =
        || Policy::pure().with_stdio().with_args().granting_with(caps::SPAWN, &["hello"]);
    let named = nursery(narrowed(), &["1", "hello", "stdio"], &both).await;
    assert!(
        named.1.contains("child 1(0) said: hello:"),
        "the named spore was refused: {}",
        named.1
    );

    // And the one it does not name is refused, though the launch offered it and the run holds
    // `spawn`. Both of the bounds that were said to settle this are satisfied here.
    let other = nursery(narrowed(), &["1", "chatter", "stdio"], &both).await;
    assert!(
        other.1.contains("denied"),
        "a spore outside the grant was spawned anyway: {}",
        other.1
    );
}

/// And a grant naming a spore the launch never offered refuses the launch, rather than covering
/// nothing in silence -- the universe being the offered set, exactly as `files`' is.
#[tokio::test]
async fn granting_a_spore_the_launch_never_offers_refuses_the_launch() {
    let rt = runtime();
    let image = rt.load_file(microbe_fixtures::fixture("nursery")).unwrap();
    let spores = vec![SporeOffer {
        name: "hello".into(),
        image: rt.load_file(microbe_fixtures::fixture("hello")).unwrap(),
        manifest: None,
        path: microbe_fixtures::fixture("hello").to_string_lossy().into_owned(),
    }];

    let err = rt
        .run_process(
            &image,
            ProcessRequest {
                args: vec!["1".into(), "hello".into(), "stdio".into()],
                policy: Policy::pure()
                    .with_stdio()
                    .with_args()
                    .granting_with(caps::SPAWN, &["nobody-offered-this"]),
                offers: Offers::default().with(caps::SPORES, spores),
                stdout: Stdout::Capture,
                ..Default::default()
            },
        )
        .await
        .expect_err("a grant naming an unoffered spore is refused");

    assert!(format!("{err:#}").contains("nobody-offered-this"), "{err:#}");
}
