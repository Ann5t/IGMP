//! Frozen API-1 messages. Keep the literals independent of the current
//! serializers so host and SDK changes cannot silently agree on a new format.
use igmp_protocol::{API, Action, Bus, Event, Input, MAX_MESSAGE, Mode, Plan};
use serde_json::json;

#[test]
fn v1_host_inputs_keep_their_names_units_and_optional_state() {
    assert_eq!(API, 1);
    assert_eq!(MAX_MESSAGE, 256 * 1024);
    for event in [
        json!({"kind":"open","seed":18446744073709551615_u64,"settings":{"weather":"rain"},"state":"old-state"}),
        json!({"kind":"wake"}),
        json!({"kind":"unavailable","lanes":["left","right"]}),
        json!({"kind":"next"}),
        json!({"kind":"ended","lane":"theme"}),
        json!({"kind":"change","settings":{"weather":"clear"}}),
        json!({"kind":"checkpoint"}),
    ] {
        let wire = json!({"now_ms":2000,"frame":96000,"rate":48000,"event":event});
        let input: Input = serde_json::from_value(wire.clone()).unwrap();
        assert_eq!(
            (input.now_ms, input.frame, input.rate),
            (2000, 96000, 48000)
        );
        assert_eq!(serde_json::to_value(&input).unwrap(), wire);
    }
    let open: Event =
        serde_json::from_value(json!({"kind":"open","seed":0,"settings":{}})).unwrap();
    assert!(matches!(open, Event::Open { state: None, .. }));
}

#[test]
fn v1_guest_actions_keep_sync_groups_curves_and_optional_effects() {
    let wire = json!({
        "wake_ms":2500, "prepare":["river"], "state":"next-state",
        "display":{"title":{"en":"Water","zh":"流水"},"detail":{"en":"","zh":""},"background":"lake"},
        "batches":[{"at_frame":96000,"actions":[
            {"op":"play","lane":"ambience",
             "choices":[{"asset":"river","gain":0.5,
                        "trim":{"ceiling":0.75,"attack_ms":2,"release_ms":4}},
                        {"asset":"local","gain":1.0}],
             "mode":"loop","bus":"effects","offset_frames":0,"fade_frames":480,
             "speed":1.0,"balance":[0.25,0.75],"motion":[[0.5,0.5],[0.75,0.25]],
             "bed":{"length":48000,"starts":[0,24000],"target_rms":0.25,"ceiling":0.75,"join":480}},
            {"op":"stop","lane":"theme","fade_frames":240,"curve":[1.0,0.5,0.0]},
            {"op":"cancel","lane":"pending"}
        ]}]
    });
    let plan: Plan = serde_json::from_value(wire.clone()).unwrap();
    assert_eq!(serde_json::to_value(&plan).unwrap(), wire);
    assert!(matches!(
        &plan.batches[0].actions[..],
        [
            Action::Play {
                mode: Mode::Loop,
                bus: Bus::Effects,
                bed: Some(_),
                ..
            },
            Action::Stop { .. },
            Action::Cancel { .. }
        ]
    ));
    for (mode, expected) in [("track", Mode::Track), ("shot", Mode::Shot)] {
        let legacy:Action=serde_json::from_value(json!({
            "op":"play","lane":"one","mode":mode,"bus":"music","choices":[{"asset":"tone","gain":1.0}],
            "offset_frames":0,"fade_frames":0,"speed":1.0,"balance":[1.0,1.0]
        })).unwrap();
        assert!(
            matches!(legacy,Action::Play{mode,bus:Bus::Music,bed:None,motion,choices,..}
            if mode==expected && motion.is_empty() && choices[0].trim.is_none())
        );
    }
    assert_eq!(serde_json::from_str::<Plan>("{}").unwrap(), Plan::default());
}

#[test]
fn v1_cannot_silently_accept_unrecognized_operations_or_extra_fields() {
    for msg in [
        r#"{"event":"play"}"#,
        r#"{"batches":[{"at_frame":0,"actions":[{"op":"open_file"}]}]}"#,
    ] {
        assert!(serde_json::from_str::<Plan>(msg).is_err());
    }
    for kind in ["wake", "next", "checkpoint"] {
        let changed = json!({"kind":kind,"time_ms":1});
        assert!(serde_json::from_value::<Event>(changed).is_err());
    }
}
