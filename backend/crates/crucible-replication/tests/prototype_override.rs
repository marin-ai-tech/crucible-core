//! Presentation prototype overrides preserve the authoritative prototype.

use std::sync::Arc;

use crucible_ecs::{Tick, World};
use crucible_map::{Vec2, create_map, spawn_at};
use crucible_players::NetUserId;
use crucible_replication::{
    PrototypeOverride, ReplicatedComponents, Replication, ReplicationConfig, register_map_states,
};

#[test]
fn overrides_are_frozen_until_entity_deletion_and_full_sync_uses_the_same_selection() {
    let mut builder = World::builder();
    crucible_map::register(&mut builder).unwrap();
    crucible_replication::register(&mut builder).unwrap();
    let mut world = builder.build().unwrap().0;
    let mut components = ReplicatedComponents::new();
    register_map_states(&mut components, world.registry()).unwrap();
    let mut replication = Replication::new(ReplicationConfig::default(), components);
    world.set_current_tick(Tick(1));
    let (map, _) = create_map(&mut world);
    let mapped = spawn_at(&mut world, map, Vec2::new(1.0, 1.0)).unwrap();
    let hidden = spawn_at(&mut world, map, Vec2::new(2.0, 1.0)).unwrap();
    world.set_entity_prototype(mapped, Some(Arc::from("Original")));
    world.set_entity_prototype(hidden, Some(Arc::from("Missing")));
    world
        .add_component(mapped, PrototypeOverride(Some(Arc::from("ClientName"))))
        .unwrap();
    world
        .add_component(hidden, PrototypeOverride(None))
        .unwrap();
    let mapped_net = world.net_entity(mapped).unwrap();
    let hidden_net = world.net_entity(hidden).unwrap();
    let user = NetUserId::new("player");
    replication.add_viewer(user.clone());
    replication.set_controlled_entity(&user, Some(mapped));
    let frame = &replication.update(&mut world)[0].frame;
    assert_eq!(
        frame.entity(mapped_net).unwrap().prototype.as_deref(),
        Some("ClientName")
    );
    assert_eq!(frame.entity(hidden_net).unwrap().prototype.as_deref(), None);
    assert_eq!(
        world.entity_meta(mapped).unwrap().prototype(),
        Some("Original")
    );
    assert_eq!(
        world.entity_meta(hidden).unwrap().prototype(),
        Some("Missing")
    );
    assert!(replication.acknowledge(&user, Tick(1)));

    world.remove_component::<PrototypeOverride>(mapped);
    world
        .add_component(mapped, PrototypeOverride(Some(Arc::from("Other"))))
        .unwrap();
    world.remove_component::<PrototypeOverride>(hidden);
    world.set_current_tick(Tick(2));
    assert!(replication.request_full_state(&user));
    let frame = &replication.update(&mut world)[0].frame;
    assert_eq!(
        frame.entity(mapped_net).unwrap().prototype.as_deref(),
        Some("ClientName")
    );
    assert_eq!(frame.entity(hidden_net).unwrap().prototype.as_deref(), None);

    world.delete(mapped);
    world.delete(hidden);
    assert!(world.get::<PrototypeOverride>(mapped).is_none());
    assert!(world.get::<PrototypeOverride>(hidden).is_none());
    world.set_current_tick(Tick(3));
    replication.update(&mut world);
    let fresh = spawn_at(&mut world, map, Vec2::new(1.0, 1.0)).unwrap();
    world.set_entity_prototype(fresh, Some(Arc::from("Fresh")));
    let fresh_net = world.net_entity(fresh).unwrap();
    replication.set_controlled_entity(&user, Some(fresh));
    world.set_current_tick(Tick(4));
    assert!(replication.request_full_state(&user));
    let frame = &replication.update(&mut world)[0].frame;
    assert_eq!(
        frame.entity(fresh_net).unwrap().prototype.as_deref(),
        Some("Fresh")
    );
    world
        .add_component(fresh, PrototypeOverride(Some(Arc::from("TooLate"))))
        .unwrap();
    world.set_current_tick(Tick(5));
    assert!(replication.request_full_state(&user));
    let frame = &replication.update(&mut world)[0].frame;
    assert_eq!(
        frame.entity(fresh_net).unwrap().prototype.as_deref(),
        Some("Fresh")
    );
}
