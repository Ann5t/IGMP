//! Reviewed copy for the preview libraries. A local catalog may reuse an ID
//! and revision, so identify the manifest Play actually opens.
use igmp_player::transport::Entry;

type Labels = (&'static str, &'static str);

struct Note {
    id: &'static str,
    manifests: &'static [&'static str],
    labels: Labels,
    offline: Option<Labels>,
}

const LOCAL_AUDIO: Labels = (
    "Offline · Brief demo if no local audio",
    "离线无原声时仅能短暂试听",
);

// r13 release and the independently checked, unremapped local build.
const MC_R13: &str = "97e110cfbd47f0663bef7223e2fb74cf8881b8d0281e68102506ee48db25d322";
const MC_R13_LOCAL: &str = "f69755e006d6b5478274185ba5f858b2357efb500991a19e8788046ac5ed2097";
const MC_R12: &str = "b2909064e56cb0b2ec2989e9def151771ce7b4a35ef1f7c12abb5ad50adb376b";
const MC_R12_HARMONY: &str = "3e0047fb9bf090392690c57de8474a52a1fad738a76a86e1ee514e8140773a61";
const MC_R11: &str = "7cacb7b6e3c34b1de90ad5d15373249437ab7c10f7861ffcb469eb1954e96e16";
const MC_R10: &str = "a1bd0010c5f671d8842bbabde6aa5f42c93437b7d8ea7de205a2d5b94f0b32a3";
const S10_R13: &str = "1ad20e9ab8b2bc874dd2684498a603d68f2ae018e8e1b7b314a5bcb989bf0c34";
const S10_R13_LOCAL: &str = "da2b1967e7c2fb66f6de6989d3235212d2bae1b04f7f0c2b52af15a1a27c125c";
const S10_R12: &str = "7a6ccdb2ac6eed664467da15a1b34ddf2f191910a7060d19472794cc9943b269";
const S10_R12_HARMONY: &str = "47113933dfc095f31987c8ccdcb4608aa87db5034054d3d5af174662fd41fb96";
const S10_R11: &str = "1b3499117116b6d242f2b320c4f9cfe3fe3a57b5040c0ef5bf02877517613a16";
const S10_R10: &str = "de3ed4d36c5f2f11128c2101ff186052cb387ab93d69be0222b453c130a20cf0";
const S10_R9: &str = "30019d8a48859e18f618361de2f2bf183f7ec64ea90a7d955e295b0d42f8b75e";

const NOTES: &[Note] = &[
    Note {
        id: "minecraft-java",
        manifests: &[MC_R13, MC_R13_LOCAL, MC_R12, MC_R12_HARMONY],
        labels: (
            "Official audio downloads after consent\nDefault world · ~400 MiB",
            "确认后下载官方音频\n默认世界约 400 MiB",
        ),
        offline: Some(LOCAL_AUDIO),
    },
    Note {
        id: "minecraft-java",
        manifests: &[MC_R11],
        labels: (
            "Official audio downloads after consent\nDefault world · ~399 MiB",
            "确认后下载官方音频\n默认世界约 399 MiB",
        ),
        offline: Some(LOCAL_AUDIO),
    },
    Note {
        id: "minecraft-java",
        manifests: &[MC_R10],
        labels: (
            "Game audio downloads after consent",
            "确认后按需下载游戏音频",
        ),
        offline: Some(LOCAL_AUDIO),
    },
    Note {
        id: "tft-set10",
        manifests: &[
            S10_R13,
            S10_R13_LOCAL,
            S10_R12,
            S10_R12_HARMONY,
            S10_R11,
            S10_R10,
        ],
        labels: (
            "Synth demo for missing game stems",
            "缺少原声分轨时播放合成示例",
        ),
        offline: None,
    },
    Note {
        id: "tft-set10",
        manifests: &[S10_R9],
        labels: (
            "Synth demo by default. Import your own game stems.",
            "默认播放合成示例，原声分轨需自行导入",
        ),
        offline: None,
    },
];

pub(super) fn labels(entry: &Entry, offline: bool) -> Option<Labels> {
    let manifest = entry.play_manifest.as_deref()?;
    let note = NOTES
        .iter()
        .find(|n| n.id == entry.id && n.manifests.contains(&manifest))?;
    Some(if offline {
        note.offline.unwrap_or(note.labels)
    } else {
        note.labels
    })
}
