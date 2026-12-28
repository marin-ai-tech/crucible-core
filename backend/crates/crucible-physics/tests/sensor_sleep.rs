use crucible_physics::{
    Body, BodyType, ContactEventKind, Fixture, PhysicsConfig, PhysicsWorld, Polygon, Shape, Vec2,
};

fn fixture(sensor: bool, wide: bool) -> Fixture {
    let (x, y) = if wide { (0.9, 0.15) } else { (0.15, 0.15) };
    let f = Fixture::new(Shape::Polygon(Polygon::rect(
        Vec2::new(-x, -y),
        Vec2::new(x, y),
    )))
    .with_collision(1, 1);
    if sensor { f.sensor() } else { f }
}

#[test]
fn sleeping_sensor_contacts_follow_external_translation() {
    for move_sensor in [false, true] {
        let mut world = PhysicsWorld::new(PhysicsConfig::robust_defaults());
        let sensor = world.add_body(
            Body::new(BodyType::Static, Vec2::new(2.0, 0.0)).with_fixture(fixture(true, false)),
        );
        let target = world
            .add_body(Body::new(BodyType::Dynamic, Vec2::ZERO).with_fixture(fixture(false, false)));
        world.body_mut(target).set_awake(false, true);
        world.step(1).unwrap();
        assert_eq!(world.drain_contact_events().count(), 0);
        let moving = if move_sensor { sensor } else { target };
        let touching = if move_sensor {
            Vec2::ZERO
        } else {
            Vec2::new(2.0, 0.0)
        };
        let separated = if move_sensor {
            Vec2::new(2.0, 0.0)
        } else {
            Vec2::ZERO
        };
        world.body_mut(moving).set_position(touching);
        world.step(2).unwrap();
        let events: Vec<_> = world.drain_contact_events().collect();
        assert_eq!(events.len(), 1, "move_sensor={move_sensor}: {events:?}");
        assert_eq!(events[0].kind, ContactEventKind::Started);
        assert!(events[0].sensor);
        assert!(!world.body(target).awake());
        world.body_mut(moving).set_position(separated);
        world.step(3).unwrap();
        let events: Vec<_> = world.drain_contact_events().collect();
        assert_eq!(events.len(), 1, "move_sensor={move_sensor}: {events:?}");
        assert_eq!(events[0].kind, ContactEventKind::Ended);
        assert!(events[0].sensor);
        assert!(!world.body(target).awake());
    }
}

#[test]
fn sleeping_sensor_contacts_follow_external_rotation() {
    for rotate_sensor in [false, true] {
        let mut world = PhysicsWorld::new(PhysicsConfig::robust_defaults());
        let sensor = world.add_body(
            Body::new(BodyType::Static, Vec2::ZERO).with_fixture(fixture(true, rotate_sensor)),
        );
        let target = world.add_body(
            Body::new(BodyType::Dynamic, Vec2::new(0.7, 0.0))
                .with_fixture(fixture(false, !rotate_sensor)),
        );
        let rotating = if rotate_sensor { sensor } else { target };
        world
            .body_mut(rotating)
            .set_angle(std::f32::consts::FRAC_PI_2);
        world.body_mut(target).set_awake(false, true);
        world.step(1).unwrap();
        assert_eq!(world.drain_contact_events().count(), 0);
        world.body_mut(rotating).set_angle(0.0);
        world.step(2).unwrap();
        let events: Vec<_> = world.drain_contact_events().collect();
        assert_eq!(events.len(), 1, "rotate_sensor={rotate_sensor}: {events:?}");
        assert_eq!(events[0].kind, ContactEventKind::Started);
        assert!(events[0].sensor);
        assert!(!world.body(target).awake());
        world
            .body_mut(rotating)
            .set_angle(std::f32::consts::FRAC_PI_2);
        world.step(3).unwrap();
        let events: Vec<_> = world.drain_contact_events().collect();
        assert_eq!(events.len(), 1, "rotate_sensor={rotate_sensor}: {events:?}");
        assert_eq!(events[0].kind, ContactEventKind::Ended);
        assert!(events[0].sensor);
        assert!(!world.body(target).awake());
    }
}
