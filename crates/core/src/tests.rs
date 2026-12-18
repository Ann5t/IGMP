use super::*;
fn gap() -> Session {
    let mut s = Session::new(1200000);
    s.play(0);
    s.ended(s.generation, 6000);
    s
}
#[test]
fn long_silence_and_single_start() {
    let mut s = gap();
    s.tick(1205999);
    assert_eq!(s.wait(1205999), Some(1));
    s.tick(1206000);
    s.tick(1300000);
    assert_eq!(s.phase, Phase::Playing(2));
    assert_eq!(s.generation, 2);
    s.ended(2, 1306000);
    assert_eq!(s.phase, Phase::Done);
}
#[test]
fn pause_after_nine_minutes() {
    let mut s = gap();
    s.pause(546000);
    s.pause(555000);
    s.tick(1300000);
    assert!(s.paused);
    assert_eq!(s.wait(1300000), None);
    s.play(1300000);
    assert_eq!(s.wait(1300000), Some(660000));
    s.tick(1959999);
    assert_eq!(s.phase, Phase::Gap);
    s.tick(1960000);
    assert_eq!(s.phase, Phase::Playing(2));
}
#[test]
fn skip_ignores_stale_end_and_timer() {
    let mut s = gap();
    s.next();
    s.ended(1, 9000);
    s.tick(1206000);
    assert_eq!(s.phase, Phase::Playing(2));
    s.next();
    s.tick(1400000);
    assert_eq!(s.phase, Phase::Done);
}
#[test]
fn play_is_idempotent() {
    let mut s = Session::new(0);
    s.play(1);
    s.play(2);
    assert_eq!(s.generation, 1);
    s.pause(3);
    s.ended(1, 4);
    assert_eq!(s.phase, Phase::Playing(1));
    s.play(5);
    s.ended(1, 6);
    s.tick(6);
    assert_eq!(s.phase, Phase::Playing(2));
}
#[test]
fn stale_completion_after_restart() {
    let mut s = gap();
    s.next();
    s.next();
    s.play(8000);
    s.ended(1, 9000);
    assert_eq!(s.phase, Phase::Playing(1));
    assert!(s.generation > 2);
}
#[test]
fn pcm_is_bounded_and_distinct() {
    let a = phrase(1, 48000);
    let b = phrase(2, 48000);
    assert_ne!(a, b);
    assert_eq!(a.len(), 288000);
    for v in [a, b] {
        assert!(v.iter().all(|x| x.is_finite() && x.abs() < 0.25));
        assert!(v.iter().any(|x| x.abs() > 0.02));
        assert!(v.last().unwrap().abs() < 0.0001);
    }
}
#[test]
fn no_overwrite_after_unclean_exit() {
    use std::fs;
    let dir = std::env::temp_dir().join(format!(
        "igmp-test-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let mut one = journal::Journal::open(&dir).unwrap();
    one.write("pause", 1).unwrap();
    drop(one);
    let mut two = journal::Journal::open(&dir).unwrap();
    two.write("exit", 0).unwrap();
    drop(two);
    let mut ids = vec![];
    for entry in fs::read_dir(&dir).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().unwrap() == "jsonl" {
            let rows: Vec<serde_json::Value> = fs::read_to_string(&path)
                .unwrap()
                .lines()
                .map(|s| serde_json::from_str(s).unwrap())
                .collect();
            assert_eq!(rows.len(), 2);
            assert_eq!(rows[1]["seq"], 2);
            ids.push(rows[0]["install"].clone());
        }
        fs::remove_file(path).unwrap();
    }
    fs::remove_dir(dir).unwrap();
    assert_eq!(ids.len(), 2);
    assert_eq!(ids[0], ids[1]);
}
