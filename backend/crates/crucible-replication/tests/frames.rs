//! State frames, deltas, and acknowledgments.
//!

mod common;

use common::{Bench, Flag, Label, Speed, Stats, component_names};
use crucible_ecs::{NetEntity, Tick};
use crucible_map::{Map, Tile, Vec2, Vector2i, create_grid, set_tile, set_world_position};
use crucible_replication::{NeutralValue, PlayerStateFrame};

fn grid_chunk_types(frame: &PlayerStateFrame, grid: NetEntity) -> Vec<i64> {
    let state = frame.entity(grid).expect("grid state");
    let component = state.component("MapGrid").expect("MapGrid state");
    let Some(NeutralValue::List(chunks)) = component.value.field("chunks") else {
        panic!("missing chunk state: {component:?}");
    };
    assert_eq!(chunks.len(), 1, "one independent chunk on this grid");
    assert_eq!(chunks[0].field("x"), Some(&NeutralValue::Int(0)));
    assert_eq!(chunks[0].field("y"), Some(&NeutralValue::Int(0)));
    let Some(NeutralValue::List(types)) = chunks[0].field("type_ids") else {
        panic!("missing tile types");
    };
    types
        .iter()
        .map(|value| match value {
            NeutralValue::Int(value) => *value,
            other => panic!("unexpected tile type {other:?}"),
        })
        .collect()
}

#[test]
fn two_grid_deltas_survive_dropped_ack_empty_chunk_and_full_recovery() {
    let mut b = Bench::new();
    let body_a = b.spawn(0.0, 0.0);
    let body_b = b.spawn(1.0, 0.0);
    let map_id = b.world.get::<Map>(b.map).unwrap().map_id();
    let grid_a = create_grid(&mut b.world, map_id, Vec2::new(-4.0, 0.0)).unwrap();
    let grid_b = create_grid(&mut b.world, map_id, Vec2::new(4.0, 0.0)).unwrap();
    let net_a = b.net(grid_a);
    let net_b = b.net(grid_b);
    let at = Vector2i::new(0, 0);
    let tile = |type_id| Tile {
        type_id,
        flags: 0,
        variant: 0,
        rotation_mirroring: 0,
    };
    set_tile(&mut b.world, grid_a, at, tile(1)).unwrap();
    set_tile(&mut b.world, grid_b, at, tile(2)).unwrap();
    let a = b.player("a", Some(body_a));
    let other = b.player("b", Some(body_b));
    let frames = b.finish_tick();
    for user in [&a, &other] {
        assert_eq!(grid_chunk_types(&frames[user].frame, net_a)[0], 1);
        assert_eq!(grid_chunk_types(&frames[user].frame, net_b)[0], 2);
    }
    b.ack(&a);
    b.ack(&other);

    b.next_tick();
    set_tile(&mut b.world, grid_a, at, Tile::EMPTY).unwrap();
    set_tile(&mut b.world, grid_b, at, tile(3)).unwrap();
    let frames = b.finish_tick();
    for user in [&a, &other] {
        assert!(
            grid_chunk_types(&frames[user].frame, net_a)
                .iter()
                .all(|&v| v == 0)
        );
        assert_eq!(grid_chunk_types(&frames[user].frame, net_b)[0], 3);
    }
    b.ack(&a);
    // The second viewer loses the frame and does not acknowledge it.
    let retry = b.step();
    assert_eq!(retry[&a].frame.from_tick, Tick(2));
    assert_eq!(retry[&other].frame.from_tick, Tick(1));
    assert!(
        grid_chunk_types(&retry[&other].frame, net_a)
            .iter()
            .all(|&v| v == 0)
    );
    assert_eq!(grid_chunk_types(&retry[&other].frame, net_b)[0], 3);
    assert!(
        retry[&a]
            .frame
            .entity(net_a)
            .and_then(|s| s.component("MapGrid"))
            .is_none()
    );
    assert!(
        retry[&a]
            .frame
            .entity(net_b)
            .and_then(|s| s.component("MapGrid"))
            .is_none()
    );
    b.ack(&a);
    b.ack(&other);

    b.next_tick();
    set_tile(&mut b.world, grid_a, at, tile(4)).unwrap();
    let recreated = b.finish_tick();
    for user in [&a, &other] {
        assert_eq!(grid_chunk_types(&recreated[user].frame, net_a)[0], 4);
        assert!(
            recreated[user]
                .frame
                .entity(net_b)
                .and_then(|s| s.component("MapGrid"))
                .is_none()
        );
    }
    b.ack(&a);
    b.ack(&other);

    assert!(b.replication.request_full_state(&other));
    let recovered = b.step();
    assert!(recovered[&other].frame.is_full());
    assert_eq!(grid_chunk_types(&recovered[&other].frame, net_a)[0], 4);
    assert_eq!(grid_chunk_types(&recovered[&other].frame, net_b)[0], 3);
}

/// An ACK for a tick does not identify a unique journal revision within that tick.
#[test]
fn ack_and_same_tick_journal_boundaries_remain_explicit() {
    use crucible_ecs::{ChangeHistoryError, EntityChangeKind};

    let mut b = Bench::new();
    let body = b.spawn(0.0, 0.0);
    let thing = b.spawn(1.0, 0.0);
    b.world.add_component(thing, Stats::default()).unwrap();
    let user = b.player("same-tick", Some(body));
    b.world.enable_change_journal();
    let before_frame = b.world.change_cursor().unwrap();
    b.finish_tick();
    b.ack(&user);
    // Another marked change after the frame has the same tick as its ACK.
    assert!(b.world.dirty::<Stats>(thing));
    let changes = b.world.changes_since(before_frame).unwrap();
    assert!(
        changes
            .iter()
            .any(|c| c.entity == thing && c.tick == Tick(1) && c.kind == EntityChangeKind::Dirty)
    );
    let before_opaque = b.world.change_cursor().unwrap();
    b.world.get_mut::<Stats>(thing).unwrap().level = 7;
    assert_eq!(
        b.world.changes_since(before_opaque),
        Err(ChangeHistoryError::Incomplete)
    );

    assert!(b.replication.request_full_state(&user));
    assert!(!b.replication.acknowledge(&user, Tick(1)));
    let full = b.step();
    let state = full[&user].frame.entity(b.net(thing)).unwrap();
    assert!(state.full);
    assert_eq!(
        state.component("Stats").unwrap().value.field("level"),
        Some(&crucible_replication::NeutralValue::Int(7))
    );
    assert!(b.replication.acknowledge(&user, Tick(2)));
}

/// Scenario: only changed state is sent.
#[test]
fn only_changes() {
    let mut b = Bench::new();
    let body = b.spawn(0.0, 0.0);
    let thing = b.spawn(2.0, 0.0);
    // Five replicated components: Transform and four test components.
    b.world.add_component(thing, Stats::default()).unwrap();
    b.world.add_component(thing, Flag::default()).unwrap();
    b.world
        .add_component(thing, Label { text: "x".into() })
        .unwrap();
    b.world.add_component(thing, Speed::default()).unwrap();
    let a = b.player("a", Some(body));
    let net = b.net(thing);

    let ups = b.finish_tick();
    let first = ups[&a].frame.entity(net).unwrap();
    assert_eq!(first.components.len(), 5);
    b.ack(&a);

    b.next_tick();
    Flag::set_on(&mut b.world, thing, true);
    let ups = b.finish_tick();
    let frame = &ups[&a].frame;
    assert_eq!(frame.from_tick, Tick(1));
    assert_eq!(
        frame.entities.len(),
        1,
        "only this entity should be sent: {frame:?}"
    );
    let state = &frame.entities[0];
    assert_eq!(state.entity, net);
    assert!(!state.full);
    assert_eq!(component_names(state), vec!["Flag"]);
    assert_eq!(state.components[0].fields, Some(Flag::FIELD_ON));
    assert!(state.component_set.is_none());
    b.ack(&a);

    // The per-field delta contains the one field that changed.
    b.next_tick();
    Stats::set_score(&mut b.world, thing, 9);
    let ups = b.finish_tick();
    let state = &ups[&a].frame.entities[0];
    assert_eq!(component_names(state), vec!["Stats"]);
    assert_eq!(state.components[0].fields, Some(Stats::FIELD_SCORE));
    assert_eq!(state.components[0].value.field_names(), vec!["score"]);
}

/// Scenario: a client requests full state.
#[test]
fn full_state_request() {
    let mut b = Bench::new();
    let body = b.spawn(0.0, 0.0);
    let thing = b.spawn(2.0, 0.0);
    b.world.add_component(thing, Stats::default()).unwrap();
    let a = b.player("a", Some(body));
    b.finish_tick();
    b.ack(&a);
    b.next_tick();
    Stats::set_level(&mut b.world, thing, 1);
    let ups = b.finish_tick();
    assert!(!ups[&a].frame.is_full());
    let stale = b.tick();

    assert!(b.replication.request_full_state(&a));
    let ups = b.step();
    let frame = &ups[&a].frame;
    assert!(frame.is_full());
    assert!(
        frame.reliable,
        "full state requested by the client is delivered reliably"
    );
    for uid in [b.map, body, thing] {
        let state = frame
            .entity(b.net(uid))
            .expect("full state includes this visible entity");
        assert!(state.full);
        assert!(state.component_set.is_some());
    }
    assert_eq!(
        component_names(frame.entity(b.net(thing)).unwrap()),
        vec!["Transform", "Stats"]
    );

    // Reject acknowledgments for frames built before the request.
    assert!(!b.replication.acknowledge(&a, stale));
    let ups = b.step();
    assert!(
        ups[&a].frame.is_full(),
        "repeat full state until it is acknowledged"
    );
    b.ack(&a);
    let ups = b.step();
    assert!(!ups[&a].frame.is_full());
    assert!(ups[&a].frame.is_empty());
}

/// Neutral replication only: this does not assert any foreign wire metadata.
#[test]
fn two_viewers_reenter_and_ack_full_states_independently() {
    let assert_body = |state: &crucible_replication::EntityState| {
        assert!(state.full);
        let set = state.component_set.as_ref().expect("full component set");
        assert_eq!(set.len(), 2);
        assert!(set.iter().any(|name| name.as_ref() == "Transform"));
        assert!(set.iter().any(|name| name.as_ref() == "Stats"));
        assert_eq!(component_names(state), vec!["Transform", "Stats"]);
    };
    let mut b = Bench::new();
    let body_a = b.spawn(0.0, 0.0);
    let body_b = b.spawn(1.0, 0.0);
    b.world.add_component(body_a, Stats::default()).unwrap();
    b.world.add_component(body_b, Stats::default()).unwrap();
    let net_a = b.net(body_a);
    let net_b = b.net(body_b);
    let a = b.player("a", Some(body_a));
    let other = b.player("b", Some(body_b));

    b.finish_tick();
    b.ack(&a);
    b.ack(&other);
    b.next_tick();
    set_world_position(&mut b.world, body_b, Vec2::new(40.0, 0.0)).unwrap();
    let exited = b.finish_tick();
    assert!(exited[&a].frame.left_view.contains(&net_b));
    assert!(exited[&other].frame.left_view.contains(&net_a));
    b.ack(&a);
    b.ack(&other);

    b.next_tick();
    set_world_position(&mut b.world, body_b, Vec2::new(1.0, 0.0)).unwrap();
    let entered = b.finish_tick();
    for (viewer, foreign) in [(&a, net_b), (&other, net_a)] {
        let state = entered[viewer]
            .frame
            .entity(foreign)
            .expect("reentered body");
        assert_body(state);
    }
    b.ack(&a);
    b.ack(&other);

    assert!(b.replication.request_full_state(&a));
    assert!(b.replication.request_full_state(&other));
    let requested = b.step();
    for viewer in [&a, &other] {
        assert!(requested[viewer].frame.is_full());
        assert!(requested[viewer].frame.reliable);
        for net in [net_a, net_b] {
            let state = requested[viewer].frame.entity(net).expect("visible body");
            assert_body(state);
        }
    }
    b.ack(&a);
    let retried = b.step();
    assert!(!retried[&a].frame.is_full());
    assert!(retried[&other].frame.is_full());
    for net in [net_a, net_b] {
        let state = retried[&other]
            .frame
            .entity(net)
            .expect("unacknowledged body");
        assert_body(state);
    }
    b.ack(&a);
    b.ack(&other);
    let settled = b.step();
    assert!(!settled[&a].frame.is_full());
    assert!(!settled[&other].frame.is_full());
}

/// Scenario: acknowledgments fall behind.
#[test]
fn acknowledgement_lag() {
    let mut b = Bench::new();
    let body = b.spawn(0.0, 0.0);
    let a = b.player("a", Some(body));
    let threshold = b.replication.config().force_ack_threshold;
    assert_eq!(threshold, 60);
    b.finish_tick();
    b.ack(&a); // Acknowledge tick 1.

    // Normal delivery while the delay remains within the threshold.
    for _ in 0..threshold {
        let ups = b.step();
        assert!(!ups[&a].frame.reliable, "tick {}", b.tick());
    }
    // At tick 62, the delay of 61 exceeds the threshold of 60.
    let ups = b.step();
    assert_eq!(ups[&a].frame.to_tick, Tick(threshold + 2));
    assert!(ups[&a].frame.reliable);

    // Normal delivery resumes after the acknowledgment.
    b.ack(&a);
    let ups = b.step();
    assert!(!ups[&a].frame.reliable);
}

/// A lost frame causes full entity state to repeat until entering view is acknowledged.
#[test]
fn unacknowledged_entry_is_repeated_in_full() {
    let mut b = Bench::new();
    let body = b.spawn(0.0, 0.0);
    let a = b.player("a", Some(body));
    b.finish_tick();
    b.ack(&a);

    b.next_tick();
    let thing = b.spawn(3.0, 0.0);
    let net = b.net(thing);
    let ups = b.finish_tick();
    assert!(ups[&a].frame.entity(net).unwrap().full);
    // No acknowledgment for the lost frame, so the next frame sends the full entity again.
    let ups = b.step();
    let frame = &ups[&a].frame;
    assert_eq!(frame.from_tick, Tick(1));
    assert!(frame.entity(net).unwrap().full);
    b.ack(&a);
    let ups = b.step();
    assert!(ups[&a].frame.entity(net).is_none());
}

/// Repeat removal until acknowledged, and send it only to players that knew about the entity.
#[test]
fn deletions_repeat_until_acknowledged() {
    let mut b = Bench::new();
    let body = b.spawn(0.0, 0.0);
    let other = b.spawn(500.0, 0.0);
    let thing = b.spawn(2.0, 0.0);
    let a = b.player("a", Some(body));
    let far = b.player("far", Some(other));
    let net = b.net(thing);
    b.finish_tick();
    b.ack(&a);
    b.ack(&far);

    b.next_tick();
    b.world.queue_delete(thing);
    let ups = b.finish_tick();
    assert_eq!(ups[&a].frame.deletions, vec![net]);
    assert!(ups[&a].frame.left_view.is_empty());
    assert!(ups[&far].frame.deletions.is_empty());
    let ups = b.step();
    assert_eq!(ups[&a].frame.deletions, vec![net]);
    b.ack(&a);
    let ups = b.step();
    assert!(ups[&a].frame.deletions.is_empty());
}

/// After component removal, a delta includes the complete remaining component list.
#[test]
fn component_removal_sends_component_set() {
    let mut b = Bench::new();
    let body = b.spawn(0.0, 0.0);
    let thing = b.spawn(2.0, 0.0);
    b.world.add_component(thing, Stats::default()).unwrap();
    b.world.add_component(thing, Flag::default()).unwrap();
    let a = b.player("a", Some(body));
    let net = b.net(thing);
    b.finish_tick();
    b.ack(&a);

    b.next_tick();
    b.world.remove_component::<Flag>(thing);
    let ups = b.finish_tick();
    let state = ups[&a].frame.entity(net).unwrap();
    let set: Vec<&str> = state
        .component_set
        .as_ref()
        .unwrap()
        .iter()
        .map(|n| n.as_ref())
        .collect();
    assert_eq!(set, vec!["Transform", "Stats"]);
    assert!(state.components.is_empty());
}

/// Every viewer sees movement through the transport-independent transform value.
#[test]
fn movement_reaches_every_viewer() {
    let mut b = Bench::new();
    let a_body = b.spawn(0.0, 0.0);
    let b_body = b.spawn(1.0, 0.0);
    let a = b.player("a", Some(a_body));
    let bb = b.player("b", Some(b_body));
    b.finish_tick();
    b.ack(&a);
    b.ack(&bb);

    b.next_tick();
    set_world_position(&mut b.world, a_body, Vec2::new(0.5, 0.25)).unwrap();
    let ups = b.finish_tick();
    for user in [&a, &bb] {
        let state = ups[user].frame.entity(b.net(a_body)).unwrap();
        let t = state.component("Transform").unwrap();
        assert_eq!(
            t.value.field("local_position"),
            Some(&crucible_replication::NeutralValue::Vec2([0.5, 0.25]))
        );
    }
}
