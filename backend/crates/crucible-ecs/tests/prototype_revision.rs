use crucible_ecs::World;

#[test]
fn prototype_revision_detects_same_tick_aba_and_is_per_generation() {
    let mut world = World::new();
    let entity = world.spawn();
    assert_eq!(world.entity_meta(entity).unwrap().prototype_revision(), 0);
    assert!(world.set_entity_prototype(entity, Some("CableHV".into())));
    let original = world.entity_meta(entity).unwrap().prototype_revision();
    let tick = world.current_tick();
    assert!(world.set_entity_prototype(entity, Some("CableMV".into())));
    assert!(world.set_entity_prototype(entity, Some("CableHV".into())));
    assert_eq!(world.current_tick(), tick);
    let meta = world.entity_meta(entity).unwrap();
    assert_eq!(meta.prototype(), Some("CableHV"));
    assert_eq!(meta.prototype_revision(), original + 2);
    assert!(world.set_entity_prototype(entity, Some("CableHV".into())));
    assert_eq!(
        world.entity_meta(entity).unwrap().prototype_revision(),
        original + 3
    );
    assert!(world.set_entity_prototype(entity, None));
    assert_eq!(world.entity_meta(entity).unwrap().prototype(), None);
    assert_eq!(
        world.entity_meta(entity).unwrap().prototype_revision(),
        original + 4
    );
    assert!(world.set_entity_prototype(entity, Some("CableHV".into())));
    assert_eq!(
        world.entity_meta(entity).unwrap().prototype_revision(),
        original + 5
    );
    assert!(world.delete(entity));
    let replacement = world.spawn();
    assert_eq!(replacement.index(), entity.index());
    assert_ne!(replacement.generation(), entity.generation());
    assert_eq!(
        world.entity_meta(replacement).unwrap().prototype_revision(),
        0
    );
    assert!(!world.set_entity_prototype(entity, Some("CableHV".into())));
}
