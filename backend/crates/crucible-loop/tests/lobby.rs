//! Lobby countdown and late join behavior, including pauses, deferrals, and return to the
//! lobby between rounds.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use crucible_ecs::{EntityUid, Tick, World};
use crucible_loop::{
    GameLoop, LateJoinError, LoopConfig, MapSelector, PreparedRoundMaps, RoundConfig, RoundFlow,
    RoundPhase, RoundPoints, RoundPreparation, SpawnPolicy, TransitionError,
};
use crucible_players::{
    ConnectionId, NetUserId, PlayerManager, Players, PlayersSystem, SessionStatus,
};

const RATE: u32 = 30;

/// Spawn policy that records whether a character joined at round start or joined late.
#[derive(Clone, Default)]
struct Spawns(Arc<Mutex<Vec<(NetUserId, &'static str)>>>);

impl SpawnPolicy for Spawns {
    fn spawn(&mut self, world: &mut World, player: &NetUserId, _role: &str) -> Option<EntityUid> {
        self.0.lock().unwrap().push((player.clone(), "start"));
        let uid = world.spawn();
        let _ = PlayerManager::enter_game(world, player);
        let _ = PlayerManager::attach(world, player, uid);
        Some(uid)
    }

    fn spawn_late_join(
        &mut self,
        world: &mut World,
        player: &NetUserId,
        _role: &str,
    ) -> Option<EntityUid> {
        self.0.lock().unwrap().push((player.clone(), "late"));
        let uid = world.spawn();
        let _ = PlayerManager::enter_game(world, player);
        let _ = PlayerManager::attach(world, player, uid);
        Some(uid)
    }
}

struct Stand {
    game: GameLoop,
    flow: RoundFlow,
    spawns: Spawns,
}

impl Stand {
    fn new(lobby_seconds: u64) -> Self {
        Self::with_maps(lobby_seconds, None)
    }

    fn with_maps(lobby_seconds: u64, map_selector: Option<Box<dyn MapSelector>>) -> Self {
        let mut builder = World::builder();
        builder.add_system(PlayersSystem);
        let (world, systems) = builder.build().unwrap();
        let game = GameLoop::new(
            LoopConfig {
                seed: Some(1),
                ..LoopConfig::default()
            },
            world,
            systems,
        );
        let spawns = Spawns::default();
        let points = RoundPoints {
            map_selector,
            spawn_policy: Some(Box::new(spawns.clone())),
            ..RoundPoints::default()
        };
        let config = RoundConfig {
            lobby_duration: Duration::from_secs(lobby_seconds),
            round_duration: Some(Duration::from_secs(5)),
            post_round_duration: Duration::from_secs(1),
        };
        Stand {
            game,
            flow: RoundFlow::new(config, points, Vec::new()),
            spawns,
        }
    }

    fn tick(&mut self) -> Tick {
        let flow = &mut self.flow;
        self.game.tick_with(&mut |world, dt| flow.update(world, dt))
    }

    fn ticks(&mut self, n: u32) {
        for _ in 0..n {
            self.tick();
        }
    }

    fn join(&mut self, name: &str) -> NetUserId {
        let user = NetUserId::new(name);
        let world = self.game.world_mut();
        PlayerManager::begin_connect(world, &user, name, ConnectionId(1), Duration::ZERO);
        PlayerManager::finish_connect(world, &user).unwrap();
        self.flow.add_player(user.clone());
        user
    }

    fn status(&self, user: &NetUserId) -> SessionStatus {
        self.game
            .world()
            .resource::<Players>()
            .unwrap()
            .session(user)
            .unwrap()
            .status()
    }
}

#[derive(Default)]
struct MapTrace {
    roots: Vec<EntityUid>,
    commits: Vec<Tick>,
}

struct StagedMaps {
    trace: Arc<Mutex<MapTrace>>,
    reject_first_commit: bool,
}

impl MapSelector for StagedMaps {
    fn load_maps(&mut self, _: &mut World, _: &RoundPreparation) -> Result<Vec<EntityUid>, String> {
        panic!("the staged selector must use prepare_maps");
    }

    fn prepare_maps(
        &mut self,
        world: &mut World,
        preparation: &RoundPreparation,
    ) -> Result<PreparedRoundMaps, String> {
        let trace = Arc::clone(&self.trace);
        let root = world.spawn();
        let prepared = world.current_tick();
        let ready = preparation.players.clone();
        let reject = {
            let mut trace = trace.lock().unwrap();
            trace.roots.push(root);
            self.reject_first_commit && trace.roots.len() == 1
        };
        Ok(PreparedRoundMaps::stage(vec![root], move |world| {
            let tick = world.current_tick();
            assert_eq!(tick.0, prepared.0 + 1);
            assert!(!world.terminating_or_deleted(root));
            let players = world.resource::<Players>().unwrap();
            for user in &ready {
                let session = players.session(user).unwrap();
                assert_eq!(session.status(), SessionStatus::Connected);
                assert!(session.entity().is_none());
            }
            trace.lock().unwrap().commits.push(tick);
            if reject {
                world.spawn();
                return Err("map checks rejected the first placement".to_owned());
            }
            Ok(())
        }))
    }
}

fn staged_lobby(reject_first_commit: bool) -> (Stand, NetUserId, Arc<Mutex<MapTrace>>) {
    let trace = Arc::new(Mutex::new(MapTrace::default()));
    let selector = StagedMaps {
        trace: Arc::clone(&trace),
        reject_first_commit,
    };
    let mut stand = Stand::with_maps(20, Some(Box::new(selector)));
    let ready = stand.join("ready");
    stand.flow.set_manual_ready(ready.clone(), true);
    stand.flow.request_start();
    (stand, ready, trace)
}

#[test]
fn staged_admission_withholds_maps_roles_and_bodies_for_one_tick() {
    let (mut stand, ready, trace) = staged_lobby(false);
    let waiting = stand.join("waiting");
    let prepared_at = stand.tick();
    let root = trace.lock().unwrap().roots[0];
    assert!(stand.game.world().exists(root));
    assert_eq!(stand.flow.phase(), RoundPhase::PreRound);
    assert!(stand.flow.maps().is_empty());
    assert!(stand.flow.current_rule().is_none());
    assert!(stand.flow.participants().is_empty());
    assert_eq!(stand.status(&ready), SessionStatus::Connected);
    let world = stand.game.world_mut();
    assert_eq!(
        stand.flow.late_join(world, &waiting),
        Err(LateJoinError::RoundNotStarted)
    );
    assert_eq!(
        stand.flow.request_transition(world, RoundPhase::InRound),
        Err(TransitionError {
            from: RoundPhase::PreRound,
            to: RoundPhase::InRound,
        })
    );
    stand.flow.update(world, 0.0);
    assert!(trace.lock().unwrap().commits.is_empty());
    assert!(stand.spawns.0.lock().unwrap().is_empty());

    let started_at = stand.tick();
    assert_eq!(started_at.0, prepared_at.0 + 1);
    assert_eq!(stand.flow.round_started_at(), Some(started_at));
    assert_eq!(stand.flow.phase(), RoundPhase::InRound);
    assert_eq!(stand.flow.maps(), &[root]);
    assert_eq!(stand.flow.participants().len(), 1);
    assert_eq!(stand.status(&ready), SessionStatus::InGame);
    assert_eq!(stand.status(&waiting), SessionStatus::Connected);
    assert_eq!(trace.lock().unwrap().commits, vec![started_at]);
    assert_eq!(*stand.spawns.0.lock().unwrap(), vec![(ready, "start")]);
}

#[test]
fn staged_commit_failure_cleans_up_before_a_fresh_round_can_retry() {
    let (mut stand, ready, trace) = staged_lobby(true);
    stand.tick();
    let root = trace.lock().unwrap().roots[0];
    let rejected_at = stand.tick();
    assert_eq!(stand.flow.phase(), RoundPhase::Lobby);
    assert_eq!(stand.flow.round(), 1);
    assert!(stand.game.world().terminating_or_deleted(root));
    assert!(stand.game.world().entities().is_empty());
    assert!(!stand.flow.is_ready(&ready));
    assert_eq!(stand.status(&ready), SessionStatus::Connected);
    assert!(stand.spawns.0.lock().unwrap().is_empty());
    assert_eq!(trace.lock().unwrap().commits, vec![rejected_at]);

    stand.flow.set_manual_ready(ready.clone(), true);
    stand.flow.request_start();
    stand.tick();
    assert_eq!(stand.flow.phase(), RoundPhase::PreRound);
    let admitted_at = stand.tick();
    assert_eq!(stand.flow.round(), 2);
    assert_eq!(stand.flow.phase(), RoundPhase::InRound);
    assert_eq!(stand.status(&ready), SessionStatus::InGame);
    assert_eq!(
        trace.lock().unwrap().commits,
        vec![rejected_at, admitted_at]
    );
}

#[test]
fn staged_admission_cancels_before_commit_when_admin_ends_or_scope_is_stale() {
    for fault in [
        "admin end",
        "replaced session",
        "readiness cleared",
        "removed root",
        "missed tick",
    ] {
        let (mut stand, ready, trace) = staged_lobby(false);
        stand.tick();
        let root = trace.lock().unwrap().roots[0];
        match fault {
            "admin end" => stand.flow.request_end("cancel staged round"),
            "replaced session" => {
                let world = stand.game.world_mut();
                PlayerManager::begin_connect(
                    world,
                    &ready,
                    "ready",
                    ConnectionId(2),
                    Duration::ZERO,
                );
                PlayerManager::finish_connect(world, &ready).unwrap();
            }
            "readiness cleared" => stand.flow.set_manual_ready(ready.clone(), false),
            "removed root" => assert!(stand.game.world_mut().queue_delete(root)),
            "missed tick" => {
                stand.game.tick();
            }
            _ => unreachable!(),
        }
        stand.tick();
        assert_eq!(stand.flow.phase(), RoundPhase::Lobby, "{fault}");
        assert!(trace.lock().unwrap().commits.is_empty(), "{fault}");
        assert!(stand.game.world().terminating_or_deleted(root), "{fault}");
        assert!(stand.spawns.0.lock().unwrap().is_empty(), "{fault}");
        assert_eq!(stand.status(&ready), SessionStatus::Connected, "{fault}");
        assert!(stand.flow.last_summary().is_none(), "{fault}");
    }
}

/// Scenario: the round starts on the tick specified by the lobby countdown.
#[test]
fn lobby_countdown_names_start_tick() {
    let mut stand = Stand::new(2);
    stand.tick();
    let countdown = stand.flow.lobby_countdown(stand.game.world()).unwrap();
    assert!(!countdown.paused);
    let start = countdown.start_tick;
    while stand.flow.phase() == RoundPhase::Lobby {
        let tick = stand.tick();
        assert!(
            tick.0 <= start.0,
            "the round did not start by tick {start:?}"
        );
    }
    assert_eq!(stand.game.world().current_tick(), start);
    assert!(stand.flow.lobby_countdown(stand.game.world()).is_none());
    assert_eq!(stand.flow.round_started_at(), Some(start));
}

/// Scenario: a paused countdown prevents the round from starting. The paused time and
/// any deferrals move the start tick.
#[test]
fn lobby_pause_and_delay_shift_start() {
    let mut stand = Stand::new(1);
    stand.tick();
    let start = stand
        .flow
        .lobby_countdown(stand.game.world())
        .unwrap()
        .start_tick;
    assert!(stand.flow.set_lobby_paused(stand.game.world(), true));
    assert!(
        !stand.flow.set_lobby_paused(stand.game.world(), true),
        "pausing twice is harmless"
    );
    stand.ticks(3 * RATE);
    assert_eq!(
        stand.flow.phase(),
        RoundPhase::Lobby,
        "the round does not start while the countdown is paused"
    );
    let paused = stand.flow.lobby_countdown(stand.game.world()).unwrap();
    assert!(paused.paused);
    assert_eq!(paused.start_tick.0, start.0 + 3 * RATE);

    assert!(stand.flow.set_lobby_paused(stand.game.world(), false));
    assert!(stand.flow.delay_start(Duration::from_secs(1)));
    let resumed = stand.flow.lobby_countdown(stand.game.world()).unwrap();
    assert!(!resumed.paused);
    assert_eq!(resumed.start_tick.0, start.0 + 3 * RATE + RATE);
    while stand.flow.phase() == RoundPhase::Lobby {
        stand.tick();
    }
    assert_eq!(stand.game.world().current_tick(), resumed.start_tick);
    assert!(
        !stand.flow.delay_start(Duration::from_secs(1)),
        "deferral is unavailable outside the lobby"
    );
}

/// Scenario: during the round, a player joins through the late-join spawn policy.
/// Requests before the round and duplicate joins are rejected.
#[test]
fn late_join_spawns_participant() {
    let mut stand = Stand::new(1);
    let early = stand.join("early");
    stand.flow.set_ready(early.clone(), true);
    let late = stand.join("late");
    assert_eq!(
        stand.flow.late_join(stand.game.world_mut(), &late),
        Err(LateJoinError::RoundNotStarted)
    );
    while stand.flow.phase() != RoundPhase::InRound {
        stand.tick();
    }
    assert_eq!(stand.status(&early), SessionStatus::InGame);
    assert_eq!(
        stand.status(&late),
        SessionStatus::Connected,
        "an unready player remains in the lobby"
    );

    let (world, flow) = (stand.game.world_mut(), &mut stand.flow);
    let body = flow.late_join(world, &late).unwrap();
    assert_eq!(stand.status(&late), SessionStatus::InGame);
    assert!(
        stand
            .flow
            .participants()
            .iter()
            .any(|p| p.player == late && p.entity == Some(body))
    );
    assert_eq!(
        stand.flow.late_join(stand.game.world_mut(), &late),
        Err(LateJoinError::AlreadyInRound)
    );
    assert_eq!(
        *stand.spawns.0.lock().unwrap(),
        vec![(early.clone(), "start"), (late.clone(), "late")]
    );
}

/// Scenario: after round results, players return to the lobby as connected.
#[test]
fn players_return_to_lobby_after_round() {
    let mut stand = Stand::new(1);
    let user = stand.join("player");
    stand.flow.set_ready(user.clone(), true);
    while stand.flow.phase() != RoundPhase::InRound {
        stand.tick();
    }
    assert_eq!(stand.status(&user), SessionStatus::InGame);
    while stand.flow.phase() != RoundPhase::Lobby {
        stand.tick();
    }
    assert_eq!(stand.status(&user), SessionStatus::Connected);
    assert!(stand.flow.lobby_countdown(stand.game.world()).is_some());
}
