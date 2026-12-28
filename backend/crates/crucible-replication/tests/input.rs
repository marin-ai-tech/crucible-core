//! Buffering player input by tick.

mod common;

use std::sync::Arc;

use common::Bench;
use crucible_ecs::Tick;
use crucible_players::{ConnectionId, NetUserId};
use crucible_replication::{
    ButtonState, ClientEvent, InputBuffer, InputCommand, InputControl, InputPayload, InputReceipt,
    NeutralValue, PlayerInput,
};

fn command(client_tick: u32, sequence: u32) -> PlayerInput {
    PlayerInput {
        client_tick: Tick(client_tick),
        sub_tick: 0,
        sequence,
        payload: InputPayload::Command(InputCommand {
            function: Arc::from("MoveUp"),
            state: ButtonState::Down,
            coordinates: None,
            target: None,
        }),
    }
}

#[test]
fn cancel_one_bound_command_preserves_other_inputs_and_deduplication() {
    let mut b = Bench::new();
    let body = b.spawn(0.0, 0.0);
    let user = NetUserId::new("targeted");
    let other = NetUserId::new("other");
    let connection = ConnectionId(41);
    let control = InputControl {
        entity: body,
        generation: 3,
        round: 9,
        track_held: false,
    };
    b.replication.set_input_connection(&user, connection);
    b.replication.set_input_connection(&other, ConnectionId(77));
    assert_eq!(
        b.replication
            .receive_bound_input(&user, command(10, 1), control),
        InputReceipt::Queued
    );
    assert_eq!(
        b.replication
            .receive_bound_input(&user, command(10, 2), control),
        InputReceipt::Queued
    );
    assert_eq!(
        b.replication
            .receive_bound_input(&other, command(10, 1), control),
        InputReceipt::Queued
    );
    assert!(
        !b.replication
            .cancel_bound_input(&user, ConnectionId(42), 1, control)
    );
    assert!(!b.replication.cancel_bound_input(
        &user,
        connection,
        1,
        InputControl {
            generation: 4,
            ..control
        }
    ));
    assert!(!b.replication.cancel_bound_input(
        &user,
        connection,
        1,
        InputControl {
            round: 10,
            ..control
        }
    ));
    let foreign_body = b.spawn(1.0, 1.0);
    assert!(!b.replication.cancel_bound_input(
        &user,
        connection,
        1,
        InputControl {
            entity: foreign_body,
            ..control
        }
    ));
    assert!(
        b.replication
            .cancel_bound_input(&user, connection, 1, control)
    );
    assert!(
        !b.replication
            .cancel_bound_input(&user, connection, 1, control)
    );
    assert_eq!(
        b.replication
            .receive_bound_input(&user, command(10, 1), control),
        InputReceipt::Duplicate
    );
    assert!(b.replication.take_due_inputs(Tick(9)).is_empty());
    assert_eq!(b.replication.inputs().last_processed(&user), 0);
    let due = b.replication.take_due_inputs(Tick(10));
    assert_eq!(due.len(), 2);
    assert!(
        due.iter()
            .any(|entry| entry.user == user && entry.input.sequence == 2)
    );
    assert!(
        due.iter()
            .any(|entry| entry.user == other && entry.input.sequence == 1)
    );
    assert_eq!(b.replication.inputs().last_processed(&user), 2);
    assert_eq!(
        b.replication
            .receive_bound_input(&user, command(10, 1), control),
        InputReceipt::Duplicate
    );
    assert!(
        !b.replication
            .cancel_bound_input(&user, connection, 2, control)
    );
    assert_eq!(
        b.replication
            .receive_bound_input(&user, command(11, 3), control),
        InputReceipt::Queued
    );
    let held = InputControl {
        track_held: true,
        ..control
    };
    assert_eq!(
        b.replication
            .receive_bound_input(&user, command(11, 4), held),
        InputReceipt::Queued
    );
    assert!(!b.replication.cancel_bound_input(&user, connection, 4, held));
    b.replication.set_input_connection(&user, ConnectionId(43));
    assert_eq!(
        b.replication
            .receive_bound_input(&user, command(11, 1), control),
        InputReceipt::Queued
    );
    assert!(
        !b.replication
            .cancel_bound_input(&user, connection, 1, control)
    );
    let due = b.replication.take_due_inputs(Tick(11));
    assert_eq!(due.len(), 1);
    assert_eq!(due[0].connection, Some(ConnectionId(43)));
}

fn client_event(client_tick: u32, sequence: u32) -> PlayerInput {
    PlayerInput {
        client_tick: Tick(client_tick),
        sub_tick: 0,
        sequence,
        payload: InputPayload::Event(ClientEvent {
            name: Arc::from("UseItem"),
            value: NeutralValue::Null,
        }),
    }
}

/// Scenario: input from a future tick.
#[test]
fn input_from_future_tick() {
    let user = NetUserId::new("a");
    let mut buffer = InputBuffer::new();
    assert_eq!(buffer.push(&user, command(12, 1)), InputReceipt::Queued);
    assert!(buffer.take_due(Tick(10)).is_empty());
    assert!(buffer.take_due(Tick(11)).is_empty());
    assert_eq!(buffer.last_processed(&user), 0);
    let due = buffer.take_due(Tick(12));
    assert_eq!(due.len(), 1);
    assert_eq!(due[0].input.sequence, 1);
    assert!(!due[0].late);
    assert_eq!(buffer.last_processed(&user), 1);
}

/// Scenario: late input.
#[test]
fn late_input() {
    let mut b = Bench::new();
    let body = b.spawn(0.0, 0.0);
    let a = b.player("a", Some(body));
    while b.tick() < Tick(101) {
        b.next_tick();
    }
    b.finish_tick();

    // Input for tick 100 arrives while the server is processing tick 102.
    b.next_tick();
    assert_eq!(b.tick(), Tick(102));
    b.replication.receive_input(&a, command(100, 4));
    let due = b.replication.take_due_inputs(b.tick());
    assert_eq!(due.len(), 1, "late input is applied in the current tick");
    assert!(due[0].late);
    let ups = b.finish_tick();
    assert_eq!(ups[&a].frame.to_tick, Tick(102));
    assert_eq!(ups[&a].frame.last_processed_input, 4);
}

/// Scenario: sequence number of processed input.
#[test]
fn processed_input_number() {
    let mut b = Bench::new();
    let body = b.spawn(0.0, 0.0);
    let a = b.player("a", Some(body));
    let ups = b.finish_tick();
    assert_eq!(ups[&a].frame.last_processed_input, 0);

    b.next_tick();
    for seq in 55..=57 {
        b.replication.receive_input(&a, command(2, seq));
    }
    let applied: Vec<u32> = b
        .replication
        .take_due_inputs(b.tick())
        .iter()
        .map(|d| d.input.sequence)
        .collect();
    assert_eq!(applied, vec![55, 56, 57]);
    let ups = b.finish_tick();
    assert_eq!(ups[&a].frame.last_processed_input, 57);
}

/// Scenario: sequence number of processed but rejected input.
#[test]
fn rejected_input_is_acknowledged_without_application() {
    let mut b = Bench::new();
    let body = b.spawn(0.0, 0.0);
    let user = b.player("a", Some(body));
    b.replication.reject_input(&user, 17);
    assert!(b.replication.take_due_inputs(b.tick()).is_empty());
    let updates = b.finish_tick();
    assert_eq!(updates[&user].frame.last_processed_input, 17);
}

/// Commands and events share sequence numbers and are applied in tick and sequence order.
#[test]
fn order_by_tick_then_sequence_shared_with_client_events() {
    let user = NetUserId::new("a");
    let mut buffer = InputBuffer::new();
    buffer.push(&user, command(5, 3));
    buffer.push(&user, client_event(4, 2));
    buffer.push(&user, command(5, 1)); // Same tick with a lower sequence number.
    buffer.push(&user, client_event(6, 4));
    let due = buffer.take_due(Tick(5));
    let order: Vec<u32> = due.iter().map(|d| d.input.sequence).collect();
    assert_eq!(order, vec![2, 1, 3]);
    assert!(matches!(due[0].input.payload, InputPayload::Event(_)));
    assert_eq!(buffer.last_processed(&user), 3);
    assert_eq!(buffer.pending(&user), 1);
    let due = buffer.take_due(Tick(6));
    assert_eq!(due[0].input.sequence, 4);
    assert_eq!(
        buffer.last_processed(&user),
        4,
        "client events are acknowledged too"
    );
}

#[test]
fn reliable_events_keep_transport_order_alongside_predicted_inputs() {
    let mut b = Bench::new();
    let actor = b.spawn(0.0, 0.0);
    let user = b.player("a", Some(actor));
    let event = |name| ClientEvent {
        name: Arc::from(name),
        value: NeutralValue::Null,
    };
    b.replication.receive_input(&user, command(12, 66));
    b.replication.receive_input(&user, command(12, 64));
    b.replication
        .receive_ordered_event(&user, Tick(12), 0, event("queue"));
    b.replication
        .receive_ordered_event(&user, Tick(12), 65, event("close"));
    assert_eq!(
        b.replication
            .receive_ordered_event(&user, Tick(12), 65, event("close")),
        InputReceipt::Duplicate
    );
    assert!(b.replication.take_due_inputs(Tick(11)).is_empty());
    let due = b.replication.take_due_inputs(Tick(12));
    let sequences: Vec<_> = due.iter().map(|accepted| accepted.input.sequence).collect();
    assert_eq!(sequences, [64, 66, 0, 65]);
    assert_eq!(b.replication.inputs().last_processed(&user), 66);
}

#[test]
fn bound_ordered_events_keep_their_origin_and_drop_on_connection_replacement() {
    let mut bench = Bench::new();
    let actor = bench.spawn(0.0, 0.0);
    let user = bench.player("ordered-origin", Some(actor));
    let connection = ConnectionId(41);
    let control = InputControl {
        entity: actor,
        generation: 7,
        round: 4,
        track_held: false,
    };
    let event = |name| ClientEvent {
        name: Arc::from(name),
        value: NeutralValue::Null,
    };
    let model = &mut bench.replication;
    model.receive_bound_ordered_event(&user, connection, Tick(10), event("first"), control);
    model.receive_ordered_event(&user, Tick(9), 0, event("second"));
    assert!(model.take_due_inputs(Tick(9)).is_empty());
    let due = model.take_due_inputs(Tick(10));
    assert_eq!(due.len(), 2);
    assert_eq!(due[0].input.payload, InputPayload::Event(event("first")));
    assert_eq!(due[0].connection, Some(connection));
    assert_eq!(due[0].control, Some(control));
    assert_eq!(due[1].input.payload, InputPayload::Event(event("second")));
    assert_eq!(due[1].control, None);
    assert_eq!(model.inputs().last_processed(&user), 0);

    model.receive_bound_ordered_event(&user, connection, Tick(11), event("old"), control);
    model.set_input_connection(&user, ConnectionId(42));
    assert!(model.take_due_inputs(Tick(11)).is_empty());
}

/// Resending accepted input does not apply it a second time.
#[test]
fn repeated_input_is_not_applied_twice() {
    let user = NetUserId::new("a");
    let mut buffer = InputBuffer::new();
    assert_eq!(buffer.push(&user, command(3, 1)), InputReceipt::Queued);
    assert_eq!(buffer.push(&user, command(3, 1)), InputReceipt::Duplicate);
    assert_eq!(buffer.take_due(Tick(3)).len(), 1);
    assert_eq!(buffer.push(&user, command(3, 1)), InputReceipt::Duplicate);
    assert!(buffer.take_due(Tick(4)).is_empty());
}

/// An adapter with two redundant lanes may hand over an older sequence after a newer
/// one was processed: with reordering allowed it is applied late and the acknowledgement stays the
/// highest processed sequence; without it the older sequence is refused as before.
#[test]
fn reordered_input_applies_an_older_sequence_late_and_keeps_the_acknowledgement() {
    let strict = NetUserId::new("strict");
    let user = NetUserId::new("reordered");
    let mut buffer = InputBuffer::new();
    buffer.allow_reordering(&user);
    for name in [&strict, &user] {
        assert_eq!(buffer.push(name, command(5, 10)), InputReceipt::Queued);
    }
    assert_eq!(buffer.take_due(Tick(5)).len(), 2);
    assert_eq!(buffer.push(&strict, command(5, 9)), InputReceipt::Duplicate);
    assert_eq!(buffer.push(&user, command(5, 9)), InputReceipt::Queued);
    // A copy that is still buffered is refused in both modes.
    assert_eq!(buffer.push(&user, command(5, 9)), InputReceipt::Duplicate);
    let due = buffer.take_due(Tick(6));
    assert_eq!(due.len(), 1);
    assert_eq!((due[0].input.sequence, due[0].late), (9, true));
    assert_eq!(buffer.last_processed(&user), 10);
    assert_eq!(buffer.last_processed(&strict), 10);

    // Another connection clears the mode with the rest of the player's input state.
    let mut b = Bench::new();
    let body = b.spawn(0.0, 0.0);
    let player = b.player("p", Some(body));
    b.replication.set_input_connection(&player, ConnectionId(1));
    b.replication.set_input_reordering(&player);
    b.replication.set_input_connection(&player, ConnectionId(2));
    assert_eq!(
        b.replication.receive_input(&player, command(7, 3)),
        InputReceipt::Queued
    );
    assert_eq!(b.replication.take_due_inputs(Tick(7)).len(), 1);
    assert_eq!(
        b.replication.receive_input(&player, command(7, 2)),
        InputReceipt::Duplicate
    );
}
