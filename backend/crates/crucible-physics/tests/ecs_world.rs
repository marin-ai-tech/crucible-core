//! Exercises the ECS physics system in an assembled server, including contact transitions
//! and replication of velocity changes.

#![cfg(feature = "world")]

use std::sync::{Arc, Mutex};

use crucible_ecs::{EntityUid, System, SystemInit, Tick, World};
use crucible_ext::{LaunchConfig, Launcher, ServerRuntime};
use crucible_map::{
    MapModule, Tile, TileDefinitions, Transform, Vec2 as MapVec2, Vector2i, anchor,
    anchored_entities, create_grid, create_map, entities_in_radius, register_tile_kind,
    set_local_position, set_local_rotation, set_parent, set_tile, spawn_at, tile_at,
};
use crucible_physics::ecs::{
    EndCollide, EndSensorCollide, Fixtures, GroundTiles, INPUT_MOVER_HELD_MOVE_BUTTONS, MODULE_ID,
    Physics, PhysicsModule, PhysicsState, StartCollide, StartSensorCollide, set_move_input,
    tile_fields, to_map,
};
use crucible_physics::{
    BodyType, Fixture, InputMover, MoveButtons, MovementSpeedModifier, Polygon, Shape, Vec2,
};
use crucible_proto::{DataRoot, PrototypeLoader, Registry};
use crucible_testkit::fixtures::{FixtureExtension, fixtures_dir, manifest};

type Hook = Arc<dyn Fn(&mut World) + Send + Sync>;

/// Test system that runs its `hook` each tick to supply scripted player input.
struct Scripted(Hook);
impl System for Scripted {
    fn update(&mut self, world: &mut World, _: f32) {
        (self.0)(world);
    }
}

/// Contact event entries record the receiving entity, the event kind, and the other entity.
#[derive(Default)]
struct ContactLog(Vec<(EntityUid, &'static str, EntityUid)>);

struct ContactRecorder;
impl System for ContactRecorder {
    fn initialize(&mut self, init: &mut SystemInit<'_>) {
        init.insert_resource(ContactLog::default());
        init.subscribe::<Physics, StartCollide, _>(|world, uid, ev| {
            world
                .resource_mut::<ContactLog>()
                .unwrap()
                .0
                .push((uid, "start", ev.other_entity));
        });
        init.subscribe::<Physics, EndCollide, _>(|world, uid, ev| {
            world
                .resource_mut::<ContactLog>()
                .unwrap()
                .0
                .push((uid, "end", ev.other_entity));
        });
        init.subscribe::<Physics, StartSensorCollide, _>(|world, uid, ev| {
            world.resource_mut::<ContactLog>().unwrap().0.push((
                uid,
                "sensor-start",
                ev.other_entity,
            ));
        });
        init.subscribe::<Physics, EndSensorCollide, _>(|world, uid, ev| {
            world.resource_mut::<ContactLog>().unwrap().0.push((
                uid,
                "sensor-end",
                ev.other_entity,
            ));
        });
    }
}

/// Server with a fixture that requires the physics module. The map module is loaded as a
/// dependency.
fn launch(hook: Hook) -> ServerRuntime {
    let ext = FixtureExtension::new(&manifest("physicsfx", "^0.3", &[MODULE_ID]), fixtures_dir())
        .on_register(move |ctx| {
            ctx.system(ContactRecorder)
                .system(Scripted(Arc::clone(&hook)));
        });
    let server = Launcher::new()
        .module(MapModule::new().with_tile_fields(tile_fields()))
        .module(PhysicsModule)
        .extension(ext)
        .launch(LaunchConfig::for_extension("physicsfx"))
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(server.modules(), vec![crucible_map::MODULE_ID, MODULE_ID]);
    server
}

fn square(half: f32, layer: u32, mask: u32) -> Fixtures {
    Fixtures::single(
        "fix1",
        Fixture::new(Shape::Polygon(Polygon::rect(
            Vec2::new(-half, -half),
            Vec2::new(half, half),
        )))
        .with_collision(layer, mask),
    )
}

fn body(
    world: &mut World,
    parent: EntityUid,
    at: (f32, f32),
    physics: Physics,
    fixtures: Fixtures,
) -> EntityUid {
    let uid = spawn_at(world, parent, crucible_map::Vec2::new(at.0, at.1)).unwrap();
    world.add_component(uid, physics).unwrap();
    world.add_component(uid, fixtures).unwrap();
    uid
}

/// Scenario: contact begins and ends.
#[test]
fn contact_start_and_end() {
    let mut server = launch(Arc::new(|_| {}));
    let world = server.world_mut();
    let (map_uid, _) = create_map(world);
    let wall = body(
        world,
        map_uid,
        (1.1, 0.0),
        Physics::new(BodyType::Static),
        square(0.5, 1, 1),
    );
    let mut moving = Physics::new(BodyType::Dynamic);
    moving.linear_velocity = Vec2::new(4.0, 0.0);
    let thing = body(world, map_uid, (0.0, 0.0), moving, square(0.5, 1, 1));

    // The dynamic body hits and rests against the static body.
    server.run_ticks(15);
    let log = &server.world().resource::<ContactLog>().unwrap().0;
    assert_eq!(
        log,
        &vec![(thing, "start", wall), (wall, "start", thing)],
        "contact started on both entities"
    );

    // Set velocity through the component to move the body away on the next step.
    Physics::set_linear_velocity(server.world_mut(), thing, Vec2::new(-4.0, 0.0));
    server.run_ticks(15);
    let log = &server.world().resource::<ContactLog>().unwrap().0;
    let count = |uid, kind| {
        log.iter()
            .filter(|(u, k, _)| *u == uid && *k == kind)
            .count()
    };
    for uid in [thing, wall] {
        assert_eq!((count(uid, "start"), count(uid, "end")), (1, 1), "{log:?}");
    }
    assert_eq!(&log[2..], &[(thing, "end", wall), (wall, "end", thing)]);
    let x = server
        .world()
        .get::<Transform>(thing)
        .unwrap()
        .world_position()
        .x;
    assert!(x < 0.0, "body moved away from the wall: x = {x}");
}

#[test]
fn non_hard_fixture_reports_contact_without_blocking_the_body() {
    let mut server = launch(Arc::new(|_| {}));
    let world = server.world_mut();
    let (map, _) = create_map(world);
    let mut fixture = square(0.5, 1, 1);
    fixture.fixtures[0].1.hard = false;
    let sensor = body(
        world,
        map,
        (1.1, 0.0),
        Physics::new(BodyType::Static),
        fixture,
    );
    let mut moving = Physics::new(BodyType::Dynamic);
    moving.linear_velocity = Vec2::new(4.0, 0.0);
    let target = body(world, map, (0.0, 0.0), moving, square(0.5, 1, 1));
    for _ in 0..40 {
        Physics::set_linear_velocity(server.world_mut(), target, Vec2::new(4.0, 0.0));
        server.run_ticks(1);
    }
    let log = &server.world().resource::<ContactLog>().unwrap().0;
    assert!(log.contains(&(sensor, "sensor-start", target)), "{log:?}");
    assert!(log.contains(&(sensor, "sensor-end", target)), "{log:?}");
    assert!(
        !log.iter()
            .any(|(_, kind, _)| *kind == "start" || *kind == "end"),
        "{log:?}"
    );
    assert!(
        server
            .world()
            .get::<Transform>(target)
            .unwrap()
            .world_position()
            .x
            > 2.1
    );
}

#[test]
fn non_hard_contact_end_on_body_deletion_is_unique_and_separate() {
    let mut server = launch(Arc::new(|_| {}));
    let world = server.world_mut();
    let (map, _) = create_map(world);
    let mut fixture = square(0.5, 1, 1);
    fixture.fixtures[0].1.hard = false;
    let sensor = body(
        world,
        map,
        (1.1, 0.0),
        Physics::new(BodyType::Static),
        fixture,
    );
    let mut moving = Physics::new(BodyType::Dynamic);
    moving.linear_velocity = Vec2::new(4.0, 0.0);
    let target = body(world, map, (0.0, 0.0), moving, square(0.5, 1, 1));
    server.run_ticks(15);
    assert!(
        server
            .world()
            .resource::<ContactLog>()
            .unwrap()
            .0
            .contains(&(sensor, "sensor-start", target))
    );
    server.world_mut().delete(target);
    server.run_ticks(2);
    let log = &server.world().resource::<ContactLog>().unwrap().0;
    assert_eq!(
        log.iter()
            .filter(|entry| **entry == (sensor, "sensor-end", target))
            .count(),
        1,
        "{log:?}"
    );
    assert!(
        !log.iter()
            .any(|(_, kind, _)| *kind == "start" || *kind == "end"),
        "{log:?}"
    );
}

/// Returns the server, both touching bodies, and the number of recorded events.
fn touching_pair() -> (ServerRuntime, EntityUid, EntityUid) {
    let mut server = launch(Arc::new(|_| {}));
    let world = server.world_mut();
    let (map_uid, _) = create_map(world);
    let wall = body(
        world,
        map_uid,
        (1.1, 0.0),
        Physics::new(BodyType::Static),
        square(0.5, 1, 1),
    );
    let mut moving = Physics::new(BodyType::Dynamic);
    moving.linear_velocity = Vec2::new(4.0, 0.0);
    let thing = body(world, map_uid, (0.0, 0.0), moving, square(0.5, 1, 1));
    server.run_ticks(15);
    let log = &server.world().resource::<ContactLog>().unwrap().0;
    assert_eq!(log.len(), 2, "contact started: {log:?}");
    (server, thing, wall)
}

/// Scenario: contact ends when a body is deleted.
#[test]
fn contact_ends_when_a_body_is_deleted() {
    let (mut server, thing, wall) = touching_pair();
    server.world_mut().delete(thing);
    let log = &server.world().resource::<ContactLog>().unwrap().0;
    assert_eq!(
        &log[2..],
        &[(thing, "end", wall), (wall, "end", thing)],
        "end contact reaches the deleted entity before deletion and the surviving entity"
    );
    server.run_ticks(2);
    let log = &server.world().resource::<ContactLog>().unwrap().0;
    assert_eq!(log.len(), 4, "end contact is not repeated: {log:?}");
}

/// Scenario: contact ends when a body is queued for deletion at the end of a tick.
#[test]
fn contact_ends_when_a_body_is_queued_for_deletion() {
    let (mut server, thing, wall) = touching_pair();
    server.world_mut().queue_delete(thing);
    server.run_ticks(1);
    let log = &server.world().resource::<ContactLog>().unwrap().0;
    assert!(
        log[2..].contains(&(wall, "end", thing)),
        "the surviving body received end contact: {log:?}"
    );
    assert!(!server.world().exists(thing));
}

/// Disabling `can_collide` ends contact on both bodies.
#[test]
fn contact_ends_when_collision_is_switched_off() {
    let (mut server, thing, wall) = touching_pair();
    Physics::set_can_collide(server.world_mut(), thing, false);
    server.run_ticks(1);
    let log = &server.world().resource::<ContactLog>().unwrap().0;
    assert_eq!(&log[2..], &[(thing, "end", wall), (wall, "end", thing)]);
}

/// Scenario: velocity changes appear in component state.
#[test]
fn velocity_change_reaches_the_state() {
    // Press up on tick 1 and release it on tick 50.
    let mob = Arc::new(Mutex::new(None::<EntityUid>));
    let input_mob = Arc::clone(&mob);
    let mut server = launch(Arc::new(move |world: &mut World| {
        let Some(uid) = *input_mob.lock().unwrap() else {
            return;
        };
        match world.current_tick().0 {
            1 => assert!(set_move_input(world, uid, 0, MoveButtons::UP, true)),
            50 => assert!(set_move_input(world, uid, 0, MoveButtons::UP, false)),
            _ => {}
        }
    }));
    let world = server.world_mut();
    let (map_uid, _) = create_map(world);
    let uid = body(
        world,
        map_uid,
        (0.5, 0.5),
        Physics {
            fixed_rotation: true,
            ..Physics::new(BodyType::KinematicController)
        },
        Fixtures::single(
            "fix1",
            Fixture::new(Shape::circle(0.35, Vec2::ZERO))
                .with_density(185.0)
                .with_collision(2, 1),
        ),
    );
    world.add_component(uid, InputMover::default()).unwrap();
    world
        .add_component(uid, MovementSpeedModifier::default())
        .unwrap();
    *mob.lock().unwrap() = Some(uid);

    let mut previous = (Vec2::ZERO, crucible_map::Vec2::new(0.5, 0.5));
    let mut velocity_at_49 = Vec2::ZERO;
    let mut changes = 0;
    for tick in 1..=150u32 {
        server.tick();
        let world = server.world();
        let velocity = world.get::<Physics>(uid).unwrap().linear_velocity;
        let position = world.get::<Transform>(uid).unwrap().world_position();
        // Each change to velocity and transform is recorded on the same tick.
        if velocity != previous.0 {
            changes += 1;
            assert_eq!(
                world.component_last_modified::<Physics>(uid),
                Some(Tick(tick)),
                "tick {tick}"
            );
            assert!(
                world
                    .fields_changed_since::<Physics>(uid, Tick(tick - 1))
                    .contains(Physics::FIELD_LINEAR_VELOCITY)
            );
        }
        if position != previous.1 {
            assert_eq!(
                world.component_last_modified::<Transform>(uid),
                Some(Tick(tick)),
                "tick {tick}"
            );
        }
        // The component value matches the physics body value.
        let state = world.resource::<PhysicsState>().unwrap();
        assert_eq!(state.body(uid).unwrap().linear_velocity(), velocity);
        if tick == 49 {
            velocity_at_49 = velocity;
        }
        if tick == 50 {
            // The release changes the body and control state on tick 50. The components
            // contain the new velocity and intent.
            assert_eq!(
                world.component_last_modified::<Physics>(uid),
                Some(Tick(50))
            );
            assert_eq!(
                world.component_last_modified::<InputMover>(uid),
                Some(Tick(50))
            );
            assert!(
                world
                    .fields_changed_since::<InputMover>(uid, Tick(49))
                    .contains(INPUT_MOVER_HELD_MOVE_BUTTONS)
            );
            assert_ne!(velocity, velocity_at_49);
            assert!(velocity.y < velocity_at_49.y, "friction slows the body");
            assert_eq!(
                world.get::<InputMover>(uid).unwrap().held_move_buttons(),
                MoveButtons::NONE
            );
        }
        previous = (velocity, position);
    }
    assert!(
        (velocity_at_49.y - 4.5).abs() < 0.05,
        "sprint speed: {velocity_at_49:?}"
    );
    // With reference friction of 20, acceleration and stopping take 30 ticks, fewer than at 2.5.
    assert!(
        changes >= 25,
        "velocity changed during acceleration and braking for {changes} ticks"
    );
    // When the body stops, it sleeps and stops being marked as changed.
    let world = server.world();
    assert_eq!(
        world.get::<Physics>(uid).unwrap().linear_velocity,
        Vec2::ZERO
    );
    assert!(world.component_last_modified::<Physics>(uid) < Some(Tick(150)));
    assert!(
        !world.get::<Physics>(uid).unwrap().awake,
        "body is sleeping"
    );
}

/// Controlled body at (0.5, 0.5) local to its map or grid.
fn spawn_mob(world: &mut World, parent: EntityUid) -> EntityUid {
    let uid = body(
        world,
        parent,
        (0.5, 0.5),
        Physics {
            fixed_rotation: true,
            ..Physics::new(BodyType::KinematicController)
        },
        Fixtures::single(
            "fix1",
            Fixture::new(Shape::circle(0.35, Vec2::ZERO))
                .with_density(185.0)
                .with_collision(2, 1),
        ),
    );
    world.add_component(uid, InputMover::default()).unwrap();
    world
        .add_component(uid, MovementSpeedModifier::default())
        .unwrap();
    uid
}

/// Delivers rightward input at `sub_tick` on tick 45, five ticks after its client tick.
/// Returns the server and body after tick 45 and its velocity after tick 44.
fn late_input_run(sub_tick: u16) -> (ServerRuntime, EntityUid, Vec2) {
    let mob = Arc::new(Mutex::new(None::<EntityUid>));
    let input_mob = Arc::clone(&mob);
    let mut server = launch(Arc::new(move |world: &mut World| {
        let Some(uid) = *input_mob.lock().unwrap() else {
            return;
        };
        // The input buffer emits the late command for the current simulation tick.
        if world.current_tick().0 == 45 {
            assert!(set_move_input(
                world,
                uid,
                sub_tick,
                MoveButtons::RIGHT,
                true
            ));
        }
    }));
    let world = server.world_mut();
    let (map_uid, _) = create_map(world);
    let uid = spawn_mob(world, map_uid);
    *mob.lock().unwrap() = Some(uid);
    server.run_ticks(44);
    let before = server.world().get::<Physics>(uid).unwrap().linear_velocity;
    server.tick();
    (server, uid, before)
}

/// Scenario: late input is applied in the current tick.
#[test]
fn late_input_is_applied_in_the_current_tick() {
    let (late, uid, before) = late_input_run(u16::MAX / 2);
    let world = late.world();
    assert_eq!(
        before,
        Vec2::ZERO,
        "the body stands still before input arrives"
    );
    let input = world.get::<InputMover>(uid).unwrap();
    assert_eq!(
        input.last_input(),
        (45, u16::MAX / 2),
        "input was applied on tick 45 rather than 40"
    );
    assert_eq!(
        world.component_last_modified::<InputMover>(uid),
        Some(Tick(45))
    );
    let late_v = world.get::<Physics>(uid).unwrap().linear_velocity;
    assert!(
        late_v.x > 0.0,
        "movement starts on the delivery tick: {late_v:?}"
    );

    // Applying the same command at the start of tick 45 contributes more movement.
    let (full, uid_full, _) = late_input_run(0);
    let full_v = full
        .world()
        .get::<Physics>(uid_full)
        .unwrap()
        .linear_velocity;
    assert!(
        late_v.x < full_v.x,
        "half a tick contributes less than a full tick: {late_v:?} < {full_v:?}"
    );
    assert_eq!(
        full.world().resource::<PhysicsState>().unwrap().last_step(),
        45
    );
}

/// Input ticks must increase monotonically. In debug builds, an out-of-order command
/// triggers an error rather than contributing movement to an earlier tick.
#[cfg(debug_assertions)]
#[test]
#[should_panic(expected = "input ticks must not decrease")]
fn input_tick_never_goes_back() {
    let mut server = launch(Arc::new(|_| {}));
    let world = server.world_mut();
    let (map_uid, _) = create_map(world);
    let uid = spawn_mob(world, map_uid);
    server.run_ticks(5);
    let world = server.world_mut();
    assert!(set_move_input(world, uid, 0, MoveButtons::UP, true));
    world.set_current_tick(Tick(3));
    set_move_input(world, uid, 0, MoveButtons::UP, false);
}

fn moving_grid_floors(world: &mut World) -> (Tile, Tile) {
    let mut registry = Registry::new();
    register_tile_kind(&mut registry, tile_fields()).unwrap();
    let mut loader = PrototypeLoader::new(&registry);
    let root = loader.add_root(DataRoot::new("moving-grid-physics"));
    loader.add_source(
        root,
        "moving-grid-tiles.yml",
        r#"
- type: tile
  id: ScenarioEmpty
  name: scenario-empty
  empty: true
- type: tile
  id: ScenarioBaseFloor
  name: scenario-base-floor
  friction: 2
- type: tile
  id: ScenarioTransportFloor
  name: scenario-transport-floor
  friction: 1
"#,
    );
    let (prototypes, _) = loader.finish(None).into_result().unwrap();
    let tile_defs = TileDefinitions::from_prototypes(&prototypes).unwrap();
    world.insert_resource(GroundTiles::from_prototypes(&prototypes, &tile_defs));
    (
        Tile::new(tile_defs.id("ScenarioBaseFloor").unwrap()),
        Tile::new(tile_defs.id("ScenarioTransportFloor").unwrap()),
    )
}

fn assert_physics_matches_transform(world: &World, uid: EntityUid) {
    let transform = world.get::<Transform>(uid).unwrap();
    let body = world.resource::<PhysicsState>().unwrap().body(uid).unwrap();
    assert!(to_map(body.position()).approx_eq(transform.world_position(), 1e-4));
    assert!((f64::from(body.angle()) - transform.world_rotation()).abs() < 1e-5);
}

fn transfer_passenger(world: &mut World, passenger: EntityUid, item: EntityUid, grid: EntityUid) {
    let [before, held_before] = [passenger, item].map(|uid| {
        let transform = world.get::<Transform>(uid).unwrap();
        (
            transform.world_position(),
            transform.world_rotation(),
            transform.teleport_count(),
        )
    });
    let old_grid = world
        .get::<Transform>(passenger)
        .unwrap()
        .grid_uid()
        .unwrap();

    set_parent(world, passenger, grid).unwrap();

    for (uid, (position, rotation, teleports)) in [(passenger, before), (item, held_before)] {
        let transform = world.get::<Transform>(uid).unwrap();
        assert_eq!(transform.grid_uid(), Some(grid));
        assert!(transform.world_position().approx_eq(position, 1e-5));
        assert!((transform.world_rotation() - rotation).abs() < 1e-5);
        assert_eq!(transform.teleport_count(), teleports);
    }
    assert_eq!(
        world.get::<Transform>(item).unwrap().parent(),
        Some(passenger)
    );
    let children = world.get::<Transform>(grid).unwrap().children();
    assert_eq!(children.iter().filter(|&&uid| uid == passenger).count(), 1);
    assert!(
        !world
            .get::<Transform>(old_grid)
            .unwrap()
            .children()
            .contains(&passenger)
    );
}

#[test]
fn stationary_body_tracks_floor_edits_map_changes_and_replacement() {
    let mut server = launch(Arc::new(|_| {}));
    let world = server.world_mut();
    let (_, map_id) = create_map(world);
    let (_, other_map_id) = create_map(world);
    let grid = create_grid(world, map_id, MapVec2::ZERO).unwrap();
    let other = create_grid(world, other_map_id, MapVec2::ZERO).unwrap();
    let (rough, smooth) = moving_grid_floors(world);
    let tile = Vector2i::new(0, 0);
    set_tile(world, grid, tile, rough).unwrap();
    set_tile(world, other, tile, rough).unwrap();
    let wall = body(
        world,
        grid,
        (0.5, 0.5),
        Physics::default(),
        square(0.4, 1, 1),
    );
    server.run_ticks(2);
    let friction = |world: &World| {
        world
            .resource::<PhysicsState>()
            .unwrap()
            .body(wall)
            .unwrap()
            .ground
            .friction
    };
    assert_eq!(friction(server.world()), 2.0);
    let modified = server.world().component_last_modified::<Physics>(wall);
    set_tile(server.world_mut(), grid, tile, smooth).unwrap();
    server.tick();
    assert_eq!(friction(server.world()), 1.0);
    assert_eq!(
        server.world().component_last_modified::<Physics>(wall),
        modified
    );

    set_parent(server.world_mut(), wall, other).unwrap();
    server.tick();
    assert_eq!(friction(server.world()), 2.0);
    assert_physics_matches_transform(server.world(), wall);

    // Equal live counts do not imply equal sets when membership changes.
    let world = server.world_mut();
    world.remove_component::<Transform>(wall);
    let new_wall = body(
        world,
        grid,
        (0.5, 0.5),
        Physics::default(),
        square(0.4, 1, 1),
    );
    server.tick();
    let state = server.world().resource::<PhysicsState>().unwrap();
    assert_eq!(state.body_count(), 1);
    assert!(state.body(wall).is_none());
    assert_eq!(state.body(new_wall).unwrap().ground.friction, 1.0);
}

#[test]
fn moving_grid_preserves_onboard_poses_and_contacts_across_grid_ownership() {
    let mut server = launch(Arc::new(|_| {}));
    let world = server.world_mut();
    let (map_uid, map_id) = create_map(world);
    // The stationary grid is registered first and wins a map-wide tile lookup in overlaps.
    let base = create_grid(world, map_id, MapVec2::ZERO).unwrap();
    let transport = create_grid(world, map_id, MapVec2::new(20.0, 20.0)).unwrap();
    let (base_floor, transport_floor) = moving_grid_floors(world);
    for x in 3..=7 {
        set_tile(world, base, Vector2i::new(x, 4), base_floor).unwrap();
    }
    for y in -2..=1 {
        set_tile(world, transport, Vector2i::new(0, y), transport_floor).unwrap();
    }
    let wall = body(
        world,
        base,
        (6.5, 4.5),
        Physics::new(BodyType::Static),
        square(0.5, 1, 2),
    );
    let cargo = body(
        world,
        transport,
        (0.5, 1.5),
        Physics::new(BodyType::Static),
        square(0.25, 1, 2),
    );
    let slot = anchor(world, cargo).unwrap();
    let passenger = spawn_mob(world, transport);
    let item = spawn_at(world, passenger, MapVec2::new(0.25, 0.0)).unwrap();
    let original = world.get::<Transform>(passenger).unwrap().world_position();
    server.tick();

    let world = server.world_mut();
    set_local_position(world, transport, MapVec2::new(5.0, 4.0)).unwrap();
    set_local_rotation(world, transport, std::f64::consts::FRAC_PI_2).unwrap();
    server.tick();

    let world = server.world();
    let positions = [
        (passenger, MapVec2::new(4.5, 4.5)),
        (cargo, MapVec2::new(3.5, 4.5)),
        (item, MapVec2::new(4.5, 4.75)),
        (wall, MapVec2::new(6.5, 4.5)),
    ];
    for (uid, expected) in positions {
        let transform = world.get::<Transform>(uid).unwrap();
        assert!(transform.world_position().approx_eq(expected, 1e-5));
        assert_eq!(transform.map_uid(), Some(map_uid));
        assert!(entities_in_radius(world, map_id, expected, 0.1).contains(&uid));
    }
    assert!(!entities_in_radius(world, map_id, original, 0.1).contains(&passenger));
    assert_eq!(anchored_entities(world, transport, slot), vec![cargo]);
    assert!(anchored_entities(world, base, slot).is_empty());
    assert_eq!(
        world.get::<Transform>(passenger).unwrap().local_position(),
        MapVec2::new(0.5, 0.5)
    );
    assert_eq!(
        world.get::<Transform>(cargo).unwrap().local_position(),
        MapVec2::new(0.5, 1.5)
    );
    for uid in [passenger, cargo, wall] {
        assert_physics_matches_transform(world, uid);
    }

    let position = world.get::<Transform>(passenger).unwrap().world_position();
    assert_eq!(tile_at(world, map_id, position).unwrap().0, base);
    let physics = world.resource::<PhysicsState>().unwrap();
    assert_eq!(physics.body(passenger).unwrap().ground.friction, 1.0);
    assert!(world.resource::<ContactLog>().unwrap().0.is_empty());

    assert!(set_move_input(
        server.world_mut(),
        passenger,
        0,
        MoveButtons::RIGHT,
        true
    ));
    server.run_ticks(40);
    let world = server.world();
    let stopped = world.get::<Transform>(passenger).unwrap().world_position();
    assert!(stopped.x > 5.3 && stopped.x < 6.0, "{stopped:?}");
    assert!((stopped.y - 4.5).abs() < 0.03, "{stopped:?}");
    let contacts = &world.resource::<ContactLog>().unwrap().0;
    assert!(
        contacts.contains(&(passenger, "start", wall)),
        "{contacts:?}"
    );
    assert!(
        contacts.contains(&(wall, "start", passenger)),
        "{contacts:?}"
    );
    assert_physics_matches_transform(world, passenger);

    let world = server.world_mut();
    assert!(set_move_input(
        world,
        passenger,
        0,
        MoveButtons::RIGHT,
        false
    ));
    Physics::set_linear_velocity(world, passenger, Vec2::ZERO);
    transfer_passenger(world, passenger, item, base);
    server.tick();
    let world = server.world();
    let physics = world.resource::<PhysicsState>().unwrap();
    assert_eq!(physics.body_count(), 3);
    assert_eq!(physics.body(passenger).unwrap().ground.friction, 2.0);
    assert_physics_matches_transform(world, passenger);

    let world = server.world_mut();
    transfer_passenger(world, passenger, item, transport);
    server.tick();
    let world = server.world();
    let physics = world.resource::<PhysicsState>().unwrap();
    assert_eq!(physics.body_count(), 3);
    assert_eq!(physics.body(passenger).unwrap().ground.friction, 1.0);
    assert_physics_matches_transform(world, passenger);

    set_local_position(server.world_mut(), transport, MapVec2::new(20.0, 20.0)).unwrap();
    server.tick();
    let world = server.world();
    assert_physics_matches_transform(world, passenger);
    assert_physics_matches_transform(world, cargo);
    let contacts = &world.resource::<ContactLog>().unwrap().0;
    assert!(contacts.contains(&(passenger, "end", wall)), "{contacts:?}");
    assert!(contacts.contains(&(wall, "end", passenger)), "{contacts:?}");
    assert_eq!(
        world.get::<Transform>(wall).unwrap().world_position(),
        MapVec2::new(6.5, 4.5)
    );
    assert_eq!(anchored_entities(world, transport, slot), vec![cargo]);
}
