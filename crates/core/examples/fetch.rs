//! Explicit development cache prefetch. Default to latest; --all is opt-in.
use igmp_core::{assets, music::Rules};
fn main() {
    let mut args = std::env::args_os().skip(1);
    let root = std::path::PathBuf::from(args.next().expect("cache root"));
    let all = args.next().is_some_and(|a| a == "--all");
    let other: Vec<_> = args.map(std::path::PathBuf::from).collect();
    for code in [108, 111, 114, 117, 120, 123, 126, 129, 132, 135, 150, 165] {
        let rules = Rules(code);
        assets::prepare(root.clone(), other.clone(), rules, 2);
        while assets::pending() {
            std::thread::sleep(std::time::Duration::from_millis(250));
        }
        eprintln!("group {} status {}", rules.group(), assets::status());
        assert_eq!(assets::status(), 101);
        if !all {
            break;
        }
    }
}
