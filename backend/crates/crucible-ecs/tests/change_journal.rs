use crucible_ecs::{
    CHANGE_JOURNAL_LIMIT, ChangeHistoryError, Component, EntityChangeKind, FieldMask, Tick, World,
    networked,
};

#[networked]
#[derive(Default)]
struct Tracked {
    value: u32,
}
impl Component for Tracked {}

#[test]
fn journal_tracks_same_tick_changes_and_independent_cursors() {
    let mut world = World::new();
    assert!(world.enable_change_journal());
    assert!(!world.enable_change_journal());
    world.set_current_tick(Tick(7));
    let start = world.change_cursor().unwrap();
    let entity = world.spawn();
    world.add_component(entity, Tracked::default()).unwrap();
    let first_reader = world.change_cursor().unwrap();
    assert!(world.dirty::<Tracked>(entity));
    let between = world.change_cursor().unwrap();
    assert!(world.dirty_fields::<Tracked>(entity, Tracked::FIELD_VALUE));
    let all = world.changes_since(start).unwrap();
    assert_eq!(
        all.iter().map(|c| c.kind).collect::<Vec<_>>(),
        [
            EntityChangeKind::Spawned,
            EntityChangeKind::ComponentAdded,
            EntityChangeKind::Dirty,
            EntityChangeKind::Dirty,
        ]
    );
    assert!(all.iter().all(|c| c.tick == Tick(7) && c.entity == entity));
    assert_eq!(world.changes_since(first_reader).unwrap(), all[2..]);
    assert_eq!(world.changes_since(between).unwrap(), all[3..]);
    assert!(
        world
            .changes_since(world.change_cursor().unwrap())
            .unwrap()
            .is_empty()
    );
    let no_component = world.spawn();
    let before_failed_dirty = world.change_cursor().unwrap();
    assert!(!world.dirty::<Tracked>(no_component));
    assert!(world.changes_since(before_failed_dirty).unwrap().is_empty());
}

#[test]
fn queue_remove_and_generation_are_recorded_without_false_successes() {
    let mut world = World::new();
    world.enable_change_journal();
    let old = world.spawn();
    world.add_component(old, Tracked::default()).unwrap();
    let cursor = world.change_cursor().unwrap();
    assert!(world.remove_component::<Tracked>(old));
    assert!(!world.remove_component::<Tracked>(old));
    assert!(!world.dirty_fields::<Tracked>(old, FieldMask::EMPTY));
    assert!(world.queue_delete(old));
    assert!(world.queue_delete(old));
    world.end_tick();
    let new = world.spawn();
    assert_ne!(old, new);
    assert_eq!(old.index(), new.index());
    assert_ne!(old.generation(), new.generation());
    let changes = world.changes_since(cursor).unwrap();
    assert_eq!(
        changes.iter().map(|c| c.kind).collect::<Vec<_>>(),
        [
            EntityChangeKind::ComponentRemoved,
            EntityChangeKind::DeletionQueued,
            EntityChangeKind::Terminating,
            EntityChangeKind::Deleted,
            EntityChangeKind::Spawned,
        ]
    );
    assert!(changes[..4].iter().all(|c| c.entity == old));
    assert_eq!(changes[4].entity, new);
}

#[test]
fn nested_lifecycle_changes_are_visible_in_revision_order() {
    use crucible_ecs::{ComponentAdd, EntityUid, System, SystemInit};
    struct Nested;
    impl System for Nested {
        fn initialize(&mut self, init: &mut SystemInit<'_>) {
            init.subscribe::<Tracked, ComponentAdd, _>(|world, uid: EntityUid, _| {
                let before = world.change_cursor().unwrap();
                assert!(world.dirty::<Tracked>(uid));
                let nested = world.changes_since(before).unwrap();
                assert_eq!(nested.len(), 1);
                assert_eq!(nested[0].kind, EntityChangeKind::Dirty);
            });
        }
    }
    let mut builder = World::builder();
    builder.add_system(Nested);
    let (mut world, _) = builder.build().unwrap();
    world.enable_change_journal();
    let entity = world.spawn();
    let cursor = world.change_cursor().unwrap();
    world.add_component(entity, Tracked::default()).unwrap();
    let changes = world.changes_since(cursor).unwrap();
    assert_eq!(
        changes.iter().map(|c| c.kind).collect::<Vec<_>>(),
        [EntityChangeKind::ComponentAdded, EntityChangeKind::Dirty]
    );
}

#[test]
fn lost_history_and_foreign_world_are_explicit() {
    let mut world = World::new();
    world.enable_change_journal();
    let old = world.change_cursor().unwrap();
    let entity = world.spawn();
    world.add_component(entity, Tracked::default()).unwrap();
    let retained = world.change_cursor().unwrap();
    for _ in 0..CHANGE_JOURNAL_LIMIT {
        assert!(world.dirty::<Tracked>(entity));
    }
    assert_eq!(world.changes_since(old), Err(ChangeHistoryError::Evicted));
    assert_eq!(
        world.changes_since(retained).unwrap().len(),
        CHANGE_JOURNAL_LIMIT
    );
    let mut other = World::new();
    assert_eq!(
        other.changes_since(retained),
        Err(ChangeHistoryError::Disabled)
    );
    other.enable_change_journal();
    assert_eq!(
        other.changes_since(retained),
        Err(ChangeHistoryError::DifferentJournal)
    );
}

#[test]
fn opaque_component_metadata_and_resource_mutations_require_rescan() {
    let mut world = World::new();
    world.enable_change_journal();
    let entity = world.spawn();
    world.add_component(entity, Tracked::default()).unwrap();

    let before = world.change_cursor().unwrap();
    world.get_mut::<Tracked>(entity).unwrap().value = 7;
    assert!(world.dirty::<Tracked>(entity));
    assert_eq!(
        world.changes_since(before),
        Err(ChangeHistoryError::Incomplete)
    );
    let rescan = world.change_cursor().unwrap();
    assert!(world.dirty::<Tracked>(entity));
    assert_eq!(world.changes_since(rescan).unwrap().len(), 1);

    let before = world.change_cursor().unwrap();
    assert!(world.set_entity_prototype(entity, Some("ServerProto".into())));
    assert_eq!(
        world.changes_since(before),
        Err(ChangeHistoryError::Incomplete)
    );
    let before = world.change_cursor().unwrap();
    world.insert_resource::<u32>(1);
    assert_eq!(
        world.changes_since(before),
        Err(ChangeHistoryError::Incomplete)
    );
    let before = world.change_cursor().unwrap();
    *world.resource_mut::<u32>().unwrap() = 2;
    assert_eq!(
        world.changes_since(before),
        Err(ChangeHistoryError::Incomplete)
    );
    let before = world.change_cursor().unwrap();
    assert_eq!(world.remove_resource::<u32>(), Some(2));
    assert_eq!(
        world.changes_since(before),
        Err(ChangeHistoryError::Incomplete)
    );
    let before = world.change_cursor().unwrap();
    assert!(world.resource_mut::<u32>().is_none());
    assert!(world.remove_resource::<u32>().is_none());
    assert!(world.changes_since(before).unwrap().is_empty());
    let missing = world.spawn();
    let before = world.change_cursor().unwrap();
    assert!(world.get_mut::<Tracked>(missing).is_none());
    assert!(world.changes_since(before).unwrap().is_empty());
}

#[test]
fn explicit_barrier_is_fail_closed_for_each_consumer() {
    let mut world = World::new();
    world.enable_change_journal();
    let old = world.change_cursor().unwrap();
    world.invalidate_change_history();
    let recovered = world.change_cursor().unwrap();
    let entity = world.spawn();
    assert_eq!(
        world.changes_since(old),
        Err(ChangeHistoryError::Incomplete)
    );
    assert_eq!(world.changes_since(recovered).unwrap()[0].entity, entity);
    assert_eq!(
        world.changes_since(old),
        Err(ChangeHistoryError::Incomplete)
    );
}
