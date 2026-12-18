slint::slint! {
    #[edition = "1.19"]
    import { AboutSlint, Palette, ScrollView } from "std-widgets.slint";
    import { Backdrop, Mark } from "../../crates/app/art/backdrop.slint";
    component Control inherits Rectangle {
        in property<string> label;
        in property<bool> primary;
        in property<int> glyph:0;
        callback tapped();
        accessible-role: button;
        accessible-label: label;
        accessible-action-default => { root.tapped(); }
        height:48px;
        background:press.pressed ? #292827 : press.has-hover ? #635f54 : primary ? #66543b : #403f3b;
        border-width:2px; border-color:primary ? #d6aa66 : #201f1e;
        Rectangle { x:2px;y:2px;width:parent.width - 4px;height:2px;background:#ffffff38; }
        if root.glyph==0:Text {text:root.label;color:#fff2d3;font-size:15px;horizontal-alignment:center;vertical-alignment:center;overflow:elide;}
        if root.glyph>0:Path {
            width:24px;height:24px;x:(root.width - self.width)/2;y:(root.height - self.height)/2;
            fill:#fff1d1;fill-rule:evenodd;
            commands:root.glyph==1?"M1 6H4L8 2V14L4 10H1ZM10 5H12V11H10ZM13 3H15V13H13Z":
                root.glyph==2?"M3 2H7V14H3ZM9 2H13V14H9Z":
                root.glyph==3?"M4 2L14 8L4 14Z":"M6 1H10V3L12 4L14 3L15 6L13 7V9L15 10L14 13L12 12L10 13V15H6V13L4 12L2 13L1 10L3 9V7L1 6L2 3L4 4L6 3ZM6 6V10H10V6Z";
        }
        press:=TouchArea { clicked=>{root.tapped();} }
    }
    export component Lab inherits Window {
        title:"IGMP · Music";
        preferred-width:960px;preferred-height:560px;min-width:280px;min-height:220px;
        in-out property<bool> accepted;
        in-out property<bool> about;
        in property<bool> offline;
        in property<bool> save-error;
        in property<string> version;
        in property<string> license-text;
        in-out property<bool> reading-license;
        in property<string> track;
        in property<string> english-track;
        property<string> shown-track:root.remix-mode && !root.zh && root.english-track!="" ? root.english-track : root.track;
        background:#112e2c;
        in-out property<int> group;in-out property<int> scene;in-out property<int> rate;
in-out property<int> music-percent:100; in-out property<bool> expanded:false; in-out property<bool> dim; in-out property<bool> nature:true;
in property<bool> tray;
 in-out property<bool> background-mode:true;
 in-out property<bool> autostart;
 out property<bool> active:phase==1||phase==2||phase==3||phase==7;
in property<int> biome:-1;in property<int> period;in property<int> weather;
function configure(){
    root.action(group>=9?235+(group - 9)*15+scene*3+rate:scene==0?208+group*3+rate:100+group*12+(scene - 1)*3+rate,false);
}
in property<int> progress:0;in property<int> phase;in property<bool> mobile;
        in-out property<bool> zh:true;
        in-out property<bool> quick:false;
        callback action(int,bool);

        in-out property<bool> s10:false;
        in-out property<bool> remix-mode:false;
        in-out property<bool> game-error:false;
        in-out property<bool> volume:false;
        in-out property<bool> visible-controls:true;
        in property<bool> suspend-effects;
        property<bool> home:accepted && !about && !expanded && !volume;
        property<bool> narrow:root.width < 630px || root.height > root.width || (root.remix-mode && root.width < 1050px);
        property<length> key-size:min(root.width,root.height)<600px ? 48px : 60px;
        property<length> gap-bottom:mobile ? 46px : root.height > root.width ? min(84px,root.height * 0.09) : 22px;
        function wake(){
            visible-controls=true;
            if (active && home && idle.running) { idle.restart(); }
        }
        changed active => { wake(); }
        changed home => { wake(); }
        idle:=Timer {
            interval:3000ms;running:root.active && root.home && root.visible-controls;
            triggered => { if (root.active && root.home) {root.visible-controls=false;} }
        }
        out property<int> visual: remix-mode ? 6 : biome < 0 ? 1 :
            weather == 2 ? 5 : weather == 1 ? 4 : period;
        if !root.dim: Backdrop {
            x:0px; y:0px; width:root.width; height:root.height;
            scene:root.visual;
            night-rain:root.period == 2 && (root.visual == 4 || root.visual == 5);
            instant:!root.home || !root.active || root.suspend-effects;
        }
        if root.home:TouchArea {
            clicked=>{root.wake();}
            changed mouse-x => {if(!root.mobile){root.wake();}}
            changed mouse-y => {if(!root.mobile){root.wake();}}
        }
        if root.home && root.remix-mode && !root.visible-controls && root.active:Text {
            text:root.shown-track;horizontal-alignment:center;stroke:#130b23;stroke-width:0.4px;color:#fff3d3;font-size:16px;
            y:root.height - root.gap-bottom - 46px;height:32px;width:root.width;overflow:elide;
        }
        if root.home && root.phase!=3 && !(root.remix-mode && !root.visible-controls && root.active):HorizontalLayout {
            width:root.narrow ? min(root.width - 24px,380px) : min(320px,root.width/2 - 164px);
            x:root.narrow ? (root.width - self.width)/2 : 22px;
            y:root.height - root.gap-bottom - (root.narrow ? root.key-size + 68px : root.key-size);
            height:42px;spacing:8px;
            alignment:root.narrow ? center : start;
            Mark {scene:root.visual;}
            Text {color:#fff3d3;font-family:root.phase==7 && !root.remix-mode ? "IGMP Lake" : "";
                font-size:root.remix-mode ? 16px : 20px;stroke:#1b1525;stroke-width:0.45px;overflow:elide;
                text:root.phase==6?(root.zh?"播放失败":"Output error"):root.phase==4?(root.zh?"已暂停":"Paused"):root.phase==1||root.phase==2?(root.zh?"原创试听":"Demo"):root.phase==7 && root.track!="" ? root.shown-track :root.phase==7?(root.zh?"音乐播放中":"Playing music"):root.remix-mode?"S10":"Minecraft";}
        }
        if root.home && (root.visible-controls || !root.active):HorizontalLayout {
            spacing:12px;width:root.key-size*3 + 36px;height:root.key-size + 12px;
            x:(root.width - self.width)/2;y:root.height - root.gap-bottom - self.height;
            Control {width:root.key-size;height:root.key-size;glyph:1;label:root.zh?"音量":"Vol";tapped=>{root.volume=true;}}
            Control {width:root.key-size + 12px;height:self.width;glyph:root.active?2:3;label:root.active?(root.zh?"暂停":"Pause"):(root.zh?"播放":"Play");tapped=>{root.wake();root.action(root.active?2:1,root.quick);}}
            Control {width:root.key-size;height:root.key-size;glyph:4;label:root.zh?"设置":"Set";tapped=>{root.expanded=true;root.s10=root.remix-mode;}}
        }
        if !root.home:Rectangle {
            width:min(root.width,480px);x:(root.width - self.width)/2;
            background:#1d1d1bf5;
            ScrollView {
              y:root.mobile?34px:6px;height:parent.height - self.y - (root.mobile?40px:6px);
              content-width:self.visible-width;
              VerticalLayout {
                width:parent.visible-width;
                padding:16px;spacing:12px;
                HorizontalLayout { height:30px;
                Text { text:"IGMP";color:#e2c68e;letter-spacing:1px;font-size:13px;font-weight:600;vertical-alignment:center;}
                if root.tray && root.accepted:Rectangle {width:48px;Text{text:root.zh?"托盘":"Tray";color:#e4ddca;vertical-alignment:center;horizontal-alignment:right;}
                    TouchArea{clicked=>{root.action(35,false);}}}
                if root.accepted:Rectangle {width:60px;
                    Text {text:root.about?(root.zh?"返回":"Back"):(root.zh?"关于":"About");color:#e4ddca;horizontal-alignment:right;vertical-alignment:center;}
                    TouchArea{clicked=>{root.about=!root.about;}}
                }
                Rectangle {width:48px;
                    Text {text:root.zh?"EN":"中文";color:#e4ddca;horizontal-alignment:right;vertical-alignment:center;}
                    TouchArea{clicked=>{root.zh=!root.zh;root.action(root.zh?31:30,false);}}
                }
            }
            if !root.accepted || root.about:VerticalLayout {
                spacing:15px;alignment:center;
                Text {text:root.about?"IGMP   "+root.version:(root.zh?"开始聆听":"Before you listen");color:#eff5e6;font-size:26px;font-weight:600;}
                Text {wrap:word-wrap;color:#e4ddca;font-size:15px;
                    text:root.zh?"IGMP 是独立开发的非官方播放器，与 Mojang 和 Microsoft 无关。音乐和音效归各自权利人所有。请仅使用你有权使用的资源。":"IGMP is an independent player, unaffiliated with Mojang or Microsoft. Audio belongs to its respective owners. Use only resources you have permission to use.";}
                Text {wrap:word-wrap;color:#e4ddca;font-size:15px;
                    text:root.offline?(root.zh?"离线播放使用本地文件或内置原创试听。诊断日志仅保存在本机。":"Offline playback uses local audio or original demos. Diagnostics stay on this device."):(root.zh?"继续后会检查版本，并从官方服务器补齐所选版本的音频，默认约 159 MiB，可能使用移动数据。诊断日志只保存在本机。":"Continuing checks versions and downloads missing audio from official servers. The default set is about 159 MiB and may use mobile data. Diagnostics stay on this device.");}
                if root.save-error:Text {text:root.zh?"无法保存，请检查存储空间":"Could not save. Check storage.";color:#f3bc94;}
                if !root.accepted:HorizontalLayout {spacing:8px;height:48px;
                    Control {label:root.zh?"退出":"Exit";tapped=>{root.action(33,false);}}
                    Control {primary:true;label:root.zh?"同意并继续":"Accept";tapped=>{root.action(32,false);}}
                }
                if root.about:Control {
                    label:root.zh?"开源许可 · GPL-3.0-only":"License · GPL-3.0-only";
                    tapped=>{root.reading-license=true;}
                }
                if root.about:Rectangle {
                    height:116px;
                    background:Palette.color-scheme == ColorScheme.dark ? #242322 : #fffaf1;
                    AboutSlint { width:parent.width; height:parent.height; }
                }
                if root.about && root.tray:Control {
                    label:root.zh?(root.background-mode?"关闭窗口 · 播放时留在托盘":"关闭窗口 · 直接退出"):(root.background-mode?"Close to tray during playback":"Close to exit");
                    tapped=>{root.background-mode=!root.background-mode;root.action(root.background-mode?37:36,false);}
                }
                if root.about:Control {
                    label:root.zh?(root.autostart?"打开时自动播放 · 开":"打开时自动播放 · 关"):(root.autostart?"Play on launch · On":"Play on launch · Off");
                    tapped=>{root.autostart=!root.autostart;root.action(root.autostart?39:38,false);}
                }
                if root.about:Text {wrap:word-wrap;color:#e4ddca;font-size:14px;text:"IGMP isn't endorsed by Riot Games and doesn't reflect the views or opinions of Riot Games or anyone officially involved in producing or managing Riot Games properties. Riot Games, and all associated properties are trademarks or registered trademarks of Riot Games, Inc.";}
                if root.about:Control {label:root.zh?"返回播放器":"Back to player";tapped=>{root.about=false;root.volume=false;root.expanded=false;root.s10=false;}}
            }


                if root.accepted && !root.about:VerticalLayout { alignment:start;
                  spacing:10px;
                  HorizontalLayout {
                    height:48px;spacing:10px;
                    Text{color:#ffedca;font-size:21px;vertical-alignment:center;text:root.volume?(root.zh?"音量":"Volume"):(root.zh?"设置":"Settings");}
                    Control {width:86px;label:root.zh?"完成":"Done";tapped=>{root.expanded=false;root.volume=false;root.s10=false;}}
                  }
                  if root.expanded:HorizontalLayout {
                    spacing:8px;height:48px;
                    Control {primary:!root.s10;label:"Minecraft";tapped=>{root.s10=false;}}
                    Control {primary:root.s10;label:root.zh?"云顶之弈 S10":"TFT Set 10";tapped=>{root.s10=true;}}
                  }
                  if root.s10:VerticalLayout { alignment:start;
                    spacing:12px;
                    Text {text:root.zh?"强音争霸 · 自动对局":"Remix Rumble · Auto";color:#ffc97c;font-size:18px;}
                    Text {wrap:word-wrap;color:#eee1cb;font-size:14px;text:root.zh?"IGMP 未获 Riot Games 背书，不代表 Riot Games 或相关制作人员的观点。相关商标归 Riot Games 所有。内置原创试听，可使用获授权的本地分轨。":"Riot Games does not endorse IGMP. IGMP does not represent the views of Riot Games or its production teams. Associated trademarks belong to Riot Games, Inc. Original demo or licensed local stems.";}
                    if root.remix-mode:Text {color:#bce3da;wrap:word-wrap;text:(root.zh?"旋律 / 和声 / 鼓   ":"Lead / chords / drums   ")+root.shown-track;}
                    if root.game-error:Text {color:#ffc49b;wrap:word-wrap;text:root.zh?"请检查 S10 分轨和存储权限":"Check S10 stems and storage access";}
                    Control {primary:true;label:root.remix-mode?(root.zh?"下一局":"Next match"):(root.zh?"切换并播放":"Switch and play");tapped=>{root.action(root.remix-mode?3:41,false);}}
                  }
                  if !root.s10 && root.expanded:VerticalLayout {
                    spacing:10px;
                    if root.remix-mode:Control {primary:true;label:root.zh?"切换到 Minecraft 并播放":"Play Minecraft";tapped=>{root.action(40,false);}}
if root.biome>=0 && root.biome!=1:Text {
    text:(root.zh?["平原","菜单","森林","繁茂洞穴","草甸","樱花林","沼泽","丛林","沙漠","恶地","雪林","积雪山坡"][root.biome]:["Plains","Menu","Forest","Lush caves","Meadow","Cherry grove","Swamp","Jungle","Desert","Badlands","Grove","Snowy slopes"][root.biome])
    +"   ·   "+(root.zh?["白天","日落","夜晚","日出"][root.period]:["Day","Dusk","Night","Dawn"][root.period])
    +"   ·   "+(root.zh?["晴","雨","雷暴","雪","阴","地下"][root.weather]:["Clear","Rain","Storm","Snow","Overcast","Underground"][root.weather]);
    color:#c0dfbc;font-size:15px;}
Control {label:root.zh?(root.nature?"环境音 · 开":"环境音 · 关"):(root.nature?"Nature · On":"Nature · Off");tapped=>{root.nature=!root.nature;root.action(root.nature?11:12,false);}}
if root.mobile:Control {label:root.zh?"黑屏常亮":"Stay awake";tapped=>{root.dim=true;root.action(9,false);}}
if root.expanded:HorizontalLayout {spacing:8px;height:48px;
Control {label:["26.4–26.4.1","26.3","26.2","26.1–26.1.2","1.21.6–10","1.21.5","1.21.2–3","1.21–1.21.1","1.20.5–6","1.21.11","1.21.4","1.20–1.20.4"][root.group];tapped=>{root.group=[1,2,3,9,5,10,7,8,11,4,6,0][root.group];root.configure();}}
Control {label:root.zh?["自动漫游","普通游戏","菜单","森林","繁茂洞穴"][root.scene]:["Auto","Game","Menu","Forest","Lush caves"][root.scene];tapped=>{root.scene=Math.mod(root.scene+1,5);root.configure();}}
}
if root.expanded:HorizontalLayout {spacing:8px;height:48px;
Control {label:root.zh?["原版间隔","较频繁","连续 · 5 秒"][root.rate]:["Default","Frequent","Constant · 5 s"][root.rate];tapped=>{root.rate=Math.mod(root.rate+1,3);root.configure();}}
Control {label:root.mobile?(root.zh?"导入音乐":"Import"):(root.zh?"音乐文件夹":"Music folder");tapped=>{root.action(8,false);}}
}
Rectangle {height:22px; Text {text:root.offline?(root.zh?"离线模式":"Offline mode"):root.progress<0?(root.zh?"部分资源不可用 · 点此重试":"Some files missing · Tap to retry"):root.progress>0 && root.progress<101?(root.zh?"正在准备原版资源  ":"Preparing audio  ")+(root.progress - 1)+"%":root.progress>=103?(root.zh?"IGMP 有新版本":"IGMP update available"):root.progress==102?(root.zh?"Java 版有新版 · 仍沿用已选版本":"New Java release · Selection unchanged"):root.progress==101?(root.zh?"原版资源已就绪":"Audio ready"):(root.zh?"曲库设置在下一首生效。":"Music settings apply on the next track.");color:#c8bda7;font-size:12px;height:18px;} TouchArea {enabled:root.progress<0; clicked=>{root.action(34,false);}}}

                    Control {label:root.zh?"下一首":"Next";tapped=>{root.action(3,root.quick);}}
                  }
if root.volume: Control { label:(root.zh?"曲目音量   ":"Track volume   ")+root.music-percent+"%";
    tapped=>{root.music-percent=root.music-percent<=25?100:root.music-percent - 25;
        root.action(root.music-percent==100?24:root.music-percent==75?23:root.music-percent==50?22:21,false);}}

                }
              }
            }
        }
if root.reading-license:Rectangle {
    background:#1d1d1b;
    TouchArea {}
    VerticalLayout {
        padding:16px; spacing:12px;
        padding-top:root.mobile ? 40px : 16px;
        Control {label:root.zh?"返回关于":"Back to About";tapped=>{root.reading-license=false;}}
        ScrollView {
            content-width:self.visible-width;
            content-height:terms.preferred-height;
            terms:=Text {
                x:0px;y:0px;width:parent.visible-width;height:self.preferred-height;
                text:root.license-text;wrap:word-wrap;color:#fff3d3;font-size:15px;vertical-alignment:top;
            }
        }
    }
}
if root.dim:Rectangle {background:black;TouchArea{clicked=>{root.dim=false;root.action(10,false);}}}
}
}
fn set_world(view:&Lab,code:i32){
    if !(1000..2200).contains(&code){return;}
    let scene=(code-1000)/100;
    let period = code / 10 % 10;
    if period > 3 || code % 10 > 2 { return; }
    let weather = match scene {
        3 => 5,
        8|9 if code%10 != 0 => 4,
        10|11 if code%10 != 0 => 3,
        _ => code%10,
    };
    if view.get_biome()!=scene { view.set_biome(scene); }
    if view.get_period()!=period { view.set_period(period); }
    if view.get_weather()!=weather { view.set_weather(weather); }
}

fn restore_rules(view:&Lab,rules:i32){
    let rules=if (0..180).contains(&rules){rules}else{108};
    if rules>=135 {view.set_group(9+(rules-135)/15);view.set_scene((rules-135)%15/3);}
    else if rules>=108 {view.set_group((rules-108)/3);view.set_scene(0);}
    else {view.set_group(rules/12);view.set_scene(1+rules/3%4);}
    view.set_rate(rules%3);
}

fn display_title(path: &std::path::Path) -> &str {
    let stem = path.file_stem().and_then(|v| v.to_str()).unwrap_or("");
    include_str!("titles.tsv")
        .lines()
        .filter_map(|row| row.split_once(' '))
        .find_map(|(id, name)| (id == stem).then_some(name))
        .unwrap_or(stem)
}

fn set_title(view:&Lab,title:String){
    if title.starts_with("S10 ") {
        let mut en=title.clone();
        for (s,t) in [("8比特","8-bit"),("朋克","Punk"),("乡村","Country"),("迪斯科","Disco"),("心之钢","Heartsteel"),("大触","ILLBEATS"),("爵士","Jazz"),("戏命师","Maestro"),("五杀","Pentakill"),("真实伤害","True Damage"),("高能流行","Hyperpop"),("序曲","Intro"),("观战","Scout"),("试听","Demo"),("本地混合","Local mix")]{
            en=en.replace(s,t);
        }
        view.set_english_track(en.into());
    }else{view.set_english_track("".into());}
    view.set_track(title.into());
}
