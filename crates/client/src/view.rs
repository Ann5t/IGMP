//! The window knows only standard controls and data supplied by a reviewed pack.
slint::slint! {
    #[edition = "1.19"]
    import { AboutSlint, Palette, ScrollView } from "std-widgets.slint";
    import "../../crates/app/art/lake.ttf";
    export struct PackRow {name:string, status:string, ready:bool, upgrade:bool, rollback:bool, selected:bool}
    export struct OptionRow {name:string,value:string,choices:[string],selected:int}
    // One quiet pixel panorama for the empty player. No asset download or timer.
    component Horizon inherits Rectangle {
        Path {
            width:100%;height:100%;viewbox-width:144;viewbox-height:42;
            fill:#375d57;
            commands:"M0 28H5V25H8V22H14V24H17V26H23V27H28V24H31V21H34V19H40V21H43V23H46V25H49V27H55V29H87V27H91V25H97V22H102V19H108V17H112V15H118V17H121V19H127V22H130V25H134V24H139V22H142V23H144V31H0Z";
        }
        Path {
            width:100%;height:100%;viewbox-width:144;viewbox-height:42;
            fill:#f7c67b;
            commands:"M60 24V20H62V16H65V13H69V12H75V13H79V16H82V20H84V24H85V26H59V24ZM57 28H87V29H57ZM59 32H81V33H59ZM70 35H84V36H70ZM66 38H76V39H66ZM41 8H42V9H41ZM100 5H102V7H100ZM23 14H24V15H23Z";
        }
        Path {
            width:100%;height:100%;viewbox-width:144;viewbox-height:42;
            fill:#82b29a;
            commands:"M0 30H21V29H33V30H43V31H54V32H26V31H0ZM88 31H101V29H122V28H132V30H144V31H129V32H88ZM34 34H46V35H34ZM91 36H110V37H91ZM15 6H20V5H26V7H31V8H15ZM111 9H120V8H124V10H129V11H111Z";
        }
    }
    component Mark inherits Rectangle {
    in property<int> symbol;
    width:32px; height:32px;
    if symbol == 1 || symbol == 3: Rectangle {
        Rectangle{x:6px;y:6px;width:20px;height:12px;background:#ffb533;}
        Rectangle{x:10px;y:3px;width:12px;height:4px;background:#ffe378;}
        Rectangle{x:3px;y:12px;width:26px;height:6px;background:#ff9329;}
        Rectangle{x:1px;y:20px;width:30px;height:3px;background:root.symbol == 1 ? #ff6626 : #ffafa0;}
        Rectangle{x:8px;y:26px;width:16px;height:2px;background:#ff9927;}
    }
    if symbol != 1 && symbol != 3: Path {
        width:26px;height:26px;x:3px;y:3px;
        fill:root.symbol == 0 ? #ffe067 : root.symbol == 6 ? #fc96ca : #c2edff;
        commands: root.symbol == 0 ? "M6 0H8V2H6ZM6 12H8V14H6ZM0 6H2V8H0ZM12 6H14V8H12ZM4 3H10V4H11V10H10V11H4V10H3V4H4Z" :
                  root.symbol == 2 ? "M4 0H8V2H6V7H8V9H13V11H11V13H4V11H2V9H0V4H2V2H4Z" :
                  root.symbol == 6 ? "M1 4H3V11H1ZM5 0H7V14H5ZM9 3H11V12H9ZM13 6H15V9H13Z" :
                  root.symbol == 5 ? "M5 0H12L7 6H11L2 16L5 9H1Z" :
                  "M3 2H5V0H10V2H12V4H14V8H0V4H3ZM2 10H4V13H2ZM6 11H8V14H6ZM10 10H12V13H10Z";
    }
}
    component Control inherits Rectangle {
        in property<string> label;
        in property<bool> primary;
        in property<bool> listing;
        in property<bool> chosen;
        in property<string> selection-label;
        in property<string> value;
        in property<bool> forward;
        in property<int> glyph:0;
        callback tapped();
        in property<bool> ghost;
        in property<bool> link;
        in property<bool> available:true;
        opacity:available?1:0.53;
        forward-focus:key;
        key:=FocusScope {
            enabled:root.available;
            key-pressed(e)=>{ if(e.text==Key.Return||e.text==" "){root.tapped();return accept;}return reject;}
        }
        accessible-role: button;
        accessible-label: chosen ? label+", "+selection-label : value=="" ? label : label+", "+value;
        accessible-enabled: available;
        accessible-action-default => { if (root.available) {root.tapped();} }
        height:48px;
        background:press.pressed ? #172121dc : press.has-hover ? #50615fd9 : (ghost || listing) ? #00000000 : primary ? #705439dd : #213232c9;
        border-width: key.has-focus || primary ? 2px : 1px; border-color:key.has-focus ? #ffd88d : (ghost || listing) ? #00000000 : primary ? #c6a263 : #fff5d544;
        if !root.ghost && !root.listing:Rectangle { x:2px;y:2px;width:parent.width - 4px;height:1px;background:#ffffff33; }
        if root.listing:Rectangle {
            height:100%;width:100%;
            Rectangle{x:2px;y:parent.height - 1px;width:parent.width - 4px;height:1px;background:#cedbc11c;}
            HorizontalLayout {
                padding-left:5px;padding-right:6px;spacing:6px;
                Text{text:root.label;color:root.chosen?#ffd48e:#faf0d9;vertical-alignment:center;font-size:15px;overflow:elide;}
                if root.chosen:Rectangle {
                    width:18px;
                    Path { x:1px;y:(parent.height - 12px)/2;width:16px;height:12px;
                        fill:#ffd48e; commands:"M0 4H3V6H5V8H6V6H8V4H10V2H12V0H16V3H14V5H12V7H10V9H8V11H6V12H4V10H2V8H0Z"; }
                }
                if root.value!="":Text{text:root.value;color:#e7c487;vertical-alignment:center;horizontal-alignment:right;font-size:14px;overflow:elide;}
                if root.forward:Rectangle {
                    width:13px;
                    Path { x:4px;y:(parent.height - 12px)/2;width:7px;height:12px;
                        fill:#a4b5a8; commands:"M0 0H2V1H3V2H4V3H5V4H6V5H7V7H6V8H5V9H4V10H3V11H2V12H0V10H1V9H2V8H3V7H4V5H3V4H2V3H1V2H0Z"; }
                }
            }
        }
        if root.glyph==0 && !root.listing:Text {x:5px;width:parent.width - 10px;text:root.label;color:#fff2d3;font-size:root.link ? 13px : 15px;horizontal-alignment:center;vertical-alignment:center;overflow:elide;}
        if root.glyph>0:Path {
            width:24px;height:24px;x:(root.width - self.width)/2;y:(root.height - self.height)/2;
            fill:#fff1d1;fill-rule:evenodd;
            commands:root.glyph==1?"M1 6H4L8 2V14L4 10H1ZM10 5H12V11H10ZM13 3H15V13H13Z":
                root.glyph==2?"M3 2H7V14H3ZM9 2H13V14H9Z":
                root.glyph==3?"M4 2L14 8L4 14Z":"M6 1H10V3L12 4L14 3L15 6L13 7V9L15 10L14 13L12 12L10 13V15H6V13L4 12L2 13L1 10L3 9V7L1 6L2 3L4 4L6 3ZM6 6V10H10V6Z";
        }
        press:=TouchArea { enabled:root.available; mouse-cursor:pointer;clicked=>{root.tapped();} }
    }

    component Level inherits HorizontalLayout {
        in property<string> label;
        in property<int> amount;
        callback adjust(int);
        height:48px; spacing:8px;
        Text {text:root.label; color:#efebd5; font-size:16px; vertical-alignment:center; overflow:elide; }
        Control {label:"−";width:48px;available:root.amount>0;tapped=>{root.adjust(max(0,root.amount - 5));} }
        Text {text:root.amount+"%";width:49px;color:#ffe7b8;horizontal-alignment:center;vertical-alignment:center;}
        Control {label:"+";width:48px;available:root.amount<100;tapped=>{root.adjust(min(100,root.amount+5));} }
    }
    export component Player inherits Window {
        title:"IGMP";
        icon: @image-url("../../crates/client/art/igmp.png");
        in property<string> system-family;
        default-font-family:system-family;
        background:#112c30;
        preferred-width:960px;preferred-height:560px;
        min-width:280px;min-height:220px;
        in property<bool> mobile;
        in property<bool> tray;
        in-out property<bool> zh:true;
        in property<bool> active;
        in property<bool> accepted;
        in property<bool> gap;
        in property<bool> offline;
        in property<bool> cached;
        in property<string> library-problem;
        in property<bool> local-library;
        in property<bool> has-last;
        in property<bool> refreshing;
        in property<int> mix;
        in property<int> ambient;
        in property<string> progress;
        in property<bool> incomplete;
        in property<string> problem;
        in property<string> attribution;
        in property<string> track;
        in property<string> status-line;
        in property<string> credit;
        in property<bool> long-track;
        in property<string> title-text;
        in property<string> detail;
        in property<string> next-text;
        in property<string> pending;
        in property<bool> imports;
        in property<string> terms;
        in property<string> terms-title;
        in property<[string]> links;
        in property<[PackRow]> packs;
        in property<[OptionRow]> options;
        in property<image> still;
        in property<int> symbol:6;
        in property<string> build;
        in property<string> license;
        // Keep the artwork edge-to-edge. Only interactive content avoids
        // display cutouts, system bars and the gesture area on each edge.
        in property<length> top-safe:root.safe-area-insets.top;
        in property<length> bottom-safe:root.safe-area-insets.bottom;
        in property<length> left-safe:root.safe-area-insets.left;
        in property<length> right-safe:root.safe-area-insets.right;
        property<length> safe-width:root.width - left-safe - right-safe;
        property<length> safe-height:root.height - top-safe - bottom-safe;
        property<length> mid:left-safe + safe-width/2;
        in-out property<int> minutes;
        in-out property<int> option-index;
        in-out property<bool> dim-title;
        in-out property<int> drift;
        property<int> return-to:2;
        out property<length> settings-offset;
        in-out property<bool> keep-open:true;
        in-out property<bool> auto-open;
        in-out property<bool> dim;
        in-out property<int> panel:1;
        in-out property<bool> controls:true;
        in-out property<bool> hidden;
        in-out property<int> confirm-kind;
        in-out property<int> confirm-row;
        in-out property<string> confirm-name;
        out property<bool> portrait:root.width < root.height * 1.22;
        out property<bool> narrow:safe-width<740px || root.height>root.width;
        property<length> key-size:min(root.width,root.height)<600px ? 48px : 60px;
        property<length> edge:bottom-safe+(root.height<400px ? 10px : root.height>root.width ? min(64px, root.height*0.07) : 24px);
        property<bool> home:panel==0 && accepted && terms=="" && !dim;
        property<bool> dialog:page==5 || page==6;
        // Cancel stays pinned at the bottom. Drop the duplicate back listing
        // when it would leave less than a few lines for the actual notice.
        property<bool> compact-dialog:dialog && safe-height < 270px;
        property<int> page:terms!="" ? 5 : confirm-kind>0 ? 6 : panel==0 && !accepted ? 1 : panel;
        property<bool> tall-panel:safe-height>540px;
        property<length> inset:root.width<365px ? 14px : root.width<700px ? 20px : 30px;
        property<length> sheet-width:min(safe-width,514px);
        property<bool> stage:!accepted && safe-width>=920px && safe-height>=450px;
        callback action(int,bool);
        callback choose(int,int);
        callback change(int);
        callback pick(int,int);
        callback sleep(int);
        callback time-left() -> int;
        callback confirm();
        callback link(int);
        callback levels(bool,int);
        callback layout(bool);
        function wake(){controls=true;if(idle.running){idle.restart();}}
        public function end-dim(){
            if (dim) {dim=false;action(9,false);wake();}
        }
        public function start-dim(with-title:bool){
            if (!mobile || !active || hidden) {return;}
            drift=0;dim-title=with-title;dim=true;panel=0;action(9,true);
        }
        public function open-option(i:int) {
            if (i<0 || i>=options.length) {return;}
            if (options[i].choices.length<=2) {change(i);return;}
            option-index=i;panel=9;
        }
        public function back()->bool{
            if (dim){end-dim();return true;}
            if (terms!="" || pending!=""){action(4,false);return true;}
            if (confirm-kind!=0){confirm-kind=0;return true;}
            if (panel==7){panel=4;return true;}
            if (panel==4){panel=accepted?return-to:1;return true;}
            if ((panel==1 && accepted) || panel==8 || panel==9 || panel==10){panel=2;return true;}
            if (panel!=0 && accepted){panel=0;wake();return true;}
            if (root.full-screen && !mobile){root.full-screen=false;return true;}
            return false;
        }
        changed panel=>{
            if(root.panel==2 || root.panel==8){root.minutes=root.time-left();}
            if(root.panel==1 || root.panel==2){root.return-to=root.panel;}
        }
        changed portrait=>{root.layout(root.portrait);}
        changed active=>{if (!root.active) {root.end-dim();} root.wake();}
        changed home=>{if(root.home){root.settings-offset=0px;}root.wake();}
        Timer {
            interval:15s;running:root.minutes>0 && (root.page==2 || root.page==8) && !root.dim && !root.hidden;
            triggered=>{root.minutes=root.time-left();}
        }
        // Shift only the low-luminance title once a minute. Full black and
        // suspended windows have no display timer or animation.
        Timer {
            interval:60s;running:root.dim && root.dim-title && !root.hidden;
            triggered=>{root.drift=mod(root.drift+1,7);}
        }
        idle:=Timer {
            interval:3000ms;running:root.active && root.home && root.controls && !root.hidden;
            triggered=>{root.controls=false;}
        }
        forward-focus:keys;
        keys:=FocusScope {
            key-pressed(e)=>{
                if(e.text==Key.Escape && root.back()){return accept;}
                if(!root.mobile && e.text==Key.F11){root.full-screen=!root.full-screen;return accept;}
                if(root.home && e.text==Key.Tab){root.wake();return reject;}
                if(root.home && e.text==" "){root.wake();root.action(root.active?2:1,false);return accept;}
                return reject;
            }
        }
        if !root.dim && !root.hidden:Rectangle {
            width:root.width;height:root.height;
            background:@linear-gradient(155deg,#244745 0%,#163638 42%,#102327 100%);
            if !root.accepted && root.stage:VerticalLayout {
                x:root.left-safe+root.safe-width*0.06;y:root.top-safe+root.safe-height/2 - 145px;height:290px;
                width:min(540px,max(210px,root.safe-width - root.sheet-width - root.safe-width*0.18));
                alignment:center; spacing:16px;
                Horizon {height:min(150px,self.width*0.292);}
                Text{text:"IGMP";font-family:"IGMP Lake";font-size:52px;color:#fff0d1;letter-spacing:2px;}
                Text{text:root.zh?"沉浸式游戏音乐播放器":"Immersive Game Music Player";font-size:16px;color:#bed2bf;wrap:word-wrap;}
            }
            if root.accepted && root.still.width>0:Image{
                width:100%;height:100%;image-fit:cover;source:root.still;
            }
            if root.accepted:Rectangle{
                y:parent.height - self.height;width:100%;
                height:min(parent.height,root.edge + (root.narrow ? 172px : 112px));
                background:@linear-gradient(180deg,#08121b00,#08121b76 68%,#08121b90);
            }
            if root.accepted && root.top-safe>0px:Rectangle{
                y:0;width:100%;height:root.top-safe+12px;
                background:@linear-gradient(180deg,#08121b72,#08121b00);
            }
        }
        if root.home && !root.hidden:TouchArea {
            clicked=>{root.wake();}
            changed mouse-x=>{if(!root.mobile){root.wake();}}
            changed mouse-y=>{if(!root.mobile){root.wake();}}
        }
        if root.home && !root.hidden:Rectangle {
            width:root.narrow ? min(root.safe-width - 24px,490px) :
                (root.controls ? min(500px,root.safe-width/2 - 146px) : min(630px,root.safe-width - 48px));
            x:root.narrow ? root.mid - self.width/2 : 24px+root.left-safe;
            y:root.height - root.edge - (root.narrow ? root.key-size + 18px + self.height : (root.key-size + self.height)/2 + 6px);
            height:root.status-line=="" ? 42px : 62px;
            HorizontalLayout {
                x:0px;y:0px;width:parent.width;height:42px;spacing:9px;alignment:root.narrow?center:start;
                Rectangle {width:32px;height:42px;Mark {x:0px;y:6px;symbol:root.symbol;}}
                Text{
                    color:#fff3d3;stroke:#1b1525;stroke-width:root.status-line=="" ? 0.45px : 0.9px;font-size:root.long-track?16px:20px;
                    text:root.track;vertical-alignment:center;overflow:elide;
                }
            }
            if root.status-line!="":Text{
                x:root.narrow ? 0px : 41px;y:38px;width:parent.width - self.x;height:22px;
                text:root.status-line;color:#fff0d8;stroke:#130f20;stroke-width:0.8px;
                font-size:root.narrow ? 14px : 15px;
                horizontal-alignment:root.narrow ? center : left;vertical-alignment:center;overflow:elide;
            }
        }
        if root.home && !root.hidden:Rectangle {
            opacity:root.controls || !root.active ? 1 : 0;
            animate opacity {duration:165ms; easing:ease-out;}
            visible:root.controls || !root.active || self.opacity>0;
            width:root.key-size*3 + 36px; height:root.key-size + 12px;
            x:root.mid - self.width/2;y:root.height - root.edge - self.height;
            Control {x:0px;y:6px;available:root.controls || !root.active;width:root.key-size;height:root.key-size;glyph:1;label:root.zh?"音量":"Volume";tapped=>{root.panel=3;}}
            Control {x:root.key-size+12px;y:0px;available:root.controls || !root.active;width:root.key-size+12px;height:self.width;glyph:root.active?2:3;label:root.active?(root.zh?"暂停":"Pause"):(root.zh?"播放":"Play");tapped=>{root.wake();root.action(root.active?2:1,false);}}
            Control {x:2*root.key-size+36px;y:6px;available:root.controls || !root.active;width:root.key-size;height:root.key-size;glyph:4;label:root.zh?"设置":"Settings";tapped=>{root.panel=2;}}
        }
        if root.home && (root.problem!="" || root.pending!=""):Rectangle {
            x:root.left-safe+12px;y:root.top-safe+10px;width:min(470px,root.safe-width - 24px);height:52px;background:#132225f5;
            HorizontalLayout{padding-left:10px;spacing:4px;
                Text{text:root.pending!=""?root.pending:root.problem;font-size:14px;color:#ffe1ac;vertical-alignment:center;wrap:word-wrap;overflow:elide;}
                Control{width:75px;ghost:true;label:root.pending!=""?(root.zh?"取消":"Cancel"):(root.zh?"查看":"Details");tapped=>{if(root.pending!=""){root.action(4,false);}else{root.panel=2;}}}
            }
        }
        if !root.home && !root.dim && !root.hidden:Rectangle {
            background:root.accepted ? #06111257 : #00000000;
            if root.accepted:TouchArea{clicked=>{root.back();}}
            sheet:=Rectangle {
                width:root.sheet-width;
                height:root.height;
                x:root.stage?root.left-safe+root.safe-width*0.94 - self.width : root.mid - self.width/2;
                background:root.accepted ? #142425fa : #102325cf;
                TouchArea{}
                VerticalLayout {
                    padding-left:root.inset;padding-right:root.inset;
                    padding-top:root.top-safe+(root.tall-panel?22px:6px);
                    padding-bottom:root.bottom-safe+8px;spacing:root.tall-panel?12px:5px;
                    if !root.compact-dialog:HorizontalLayout {
                        height:50px;spacing:8px;
                        Text{
                            text:root.page==1 ? (root.local-library?(root.zh?"本机声景库":"Local library"):(root.zh?"声景库":"Soundscapes")) :
                                root.page==2 ? (root.zh?"设置":"Settings") :
                                root.page==3 ? (root.zh?"音量":"Volume") :
                                root.page==5 ? (root.zh?"使用说明":"Before you play") :
                                root.page==6 ? (root.confirm-kind==2?(root.zh?"恢复备份":"Restore backup"):(root.zh?"更新声景":"Update soundscape")) :
                                root.page==7 ? "GPL-3.0" :
                                root.page==8 ? (root.zh?"定时关闭":"Sleep timer") :
                                root.page==9 ? root.options[root.option-index].name :
                                root.page==10 ? (root.zh?"屏幕常亮":"Stay awake") : (root.zh?"关于 IGMP":"About IGMP");
                            font-size:root.width<350px?20px:24px;font-weight:600;vertical-alignment:center;color:#fff2d5;overflow:elide;
                        }
                        if root.page==1:Control {ghost:true;width:76px;available:!root.refreshing;label:root.zh?(root.refreshing?"刷新中":"刷新"):(root.refreshing?"Syncing":"Refresh");tapped=>{root.action(5,false);}}
                        if root.accepted || root.page!=1:Control {ghost:true;width:60px;label:root.zh?"返回":"Back";tapped=>{root.back();}}
                    }
                    if root.problem!="" && !root.dialog && root.height>=430px:VerticalLayout{
                        spacing:8px;vertical-stretch:0;alignment:start;
                        Text {text:root.problem;wrap:word-wrap;color:#ffd6a9;font-size:14px;}
                        Control {label:root.zh?"重试":"Retry";tapped=>{root.action(6,false);}}
                    }
                    if root.pending!="" && !root.dialog:HorizontalLayout{
                        height:48px;spacing:8px;
                        Text{text:root.pending;color:#ffe1ab;font-size:15px;overflow:elide;vertical-alignment:center;}
                        Control{label:root.zh?"取消":"Cancel";width:82px;tapped=>{root.action(4,false);}}
                    }
                    area:=ScrollView {
                        content-width:self.visible-width;vertical-stretch:1;
                        mouse-drag-pan-enabled:root.mobile;
                        property<int> tab:root.page;
                        changed content-y=>{if(root.page==2){root.settings-offset=self.content-y;}}
                        changed tab=>{self.content-y=root.page==2 ? root.settings-offset : 0px;}
                        VerticalLayout {
                            width:parent.visible-width; spacing:root.tall-panel?14px:9px;
                            padding-right:root.tall-panel && root.page==1 && root.packs.length<3 && !root.has-last ? 0px : 12px;
                            alignment:start;
                            if root.problem!="" && !root.dialog && root.height<430px:VerticalLayout{
                                spacing:8px;
                                Text{text:root.problem;wrap:word-wrap;color:#ffd6a9;font-size:14px;}
                                Control{label:root.zh?"重试":"Retry";tapped=>{root.action(6,false);}}
                            }
                            padding-top:4px;padding-bottom:18px;
                            if root.page==1:VerticalLayout {
                                spacing:root.tall-panel?16px:10px;alignment:start;
                                if !root.accepted && !root.stage && root.tall-panel:Horizon {height:min(116px,self.width*0.292);}
                                if !root.accepted && !root.stage && root.tall-panel:Text {
                                    text:"IGMP";font-family:"IGMP Lake";font-size:28px;horizontal-alignment:center;letter-spacing:1px;color:#e9c888;
                                }
                                if root.has-last && !root.accepted:Control{primary:true;label:root.zh?"继续播放":"Resume";tapped=>{root.action(1,false);}}
                                if root.packs.length==0 && root.problem=="":Text{
                                    text:root.refreshing?(root.zh?"正在读取声景库…":"Loading soundscapes…"):(root.zh?"暂时没有可用的声景。":"No soundscapes available.");
                                    color:#ccddce;wrap:word-wrap;font-size:15px;
                                }
                                if root.cached && !root.refreshing && root.problem=="":Text{
                                    text:root.library-problem!="" ? root.library-problem : (root.zh?"正在使用本机保存的目录。":"Showing the saved catalog.");
                                    wrap:word-wrap;color:#eac78f;font-size:14px;
                                }
                                for p[i] in root.packs:VerticalLayout {
                                    spacing:8px;
                                    Rectangle{height:1px;background:#48615d;}
                                    HorizontalLayout{
                                        spacing:8px;
                                        VerticalLayout {
                                            // Leave room for wrapped source notes above the gesture bar.
                                            spacing:root.safe-height<200px?0px:4px;
                                            padding-top:root.safe-height<200px?0px:6px;padding-bottom:6px;
                                            Text{text:p.name;color:p.selected?#ffdb96:#fbf3df;wrap:word-wrap;font-size:root.width<390px?16px:18px;font-weight:500;}
                                            Text{text:p.status;color:#bfd1c6;wrap:word-wrap;font-size:14px;}
                                        }
                                        Control {width:root.width<400px?72px:94px;primary:p.selected;available:p.ready;
                                            label:p.selected?(root.zh?"返回":"Back"):(root.zh?"播放":"Play");
                                            tapped=>{if(p.selected){root.panel=0;}else{root.choose(i,0);}}
                                        }
                                    }
                                    if p.upgrade || p.rollback:HorizontalLayout{
                                        spacing:8px;
                                        if p.upgrade:Control {label:root.zh?"更新":"Update";tapped=>{root.confirm-kind=1;root.confirm-row=i;root.confirm-name=p.name;}}
                                        if p.rollback:Control {label:root.zh?"恢复备份":"Restore";tapped=>{root.confirm-kind=2;root.confirm-row=i;root.confirm-name=p.name;}}
                                    }
                                }
                                if root.packs.length>0:Text{
                                    text:root.offline ? (root.zh?"离线模式仅使用本机文件，不下载资源。":"Offline mode uses local files only. No downloads.") :
                                        (root.zh?"选中后才会准备该声景的资源。":"Files are prepared when you select a soundscape.");
                                    font-size:14px;wrap:word-wrap;color:#a7c5bc;
                                }
                                if !root.accepted:HorizontalLayout{
                                    spacing:8px;
                                    Control {ghost:true;label:root.zh?"English":"简体中文";tapped=>{root.action(7,!root.zh);}}
                                    Control {ghost:true;label:root.zh?"关于":"About";tapped=>{root.panel=4;}}
                                }
                            }
                            if root.page==2:VerticalLayout{
                                spacing:3px;
                                Text{text:root.title-text;color:#f8d498;font-size:18px;wrap:word-wrap;}
                                if root.credit!="":Text{text:root.credit;color:#f2daab;font-size:15px;wrap:word-wrap;}
                                if root.detail!="":Text{text:root.detail;color:#c7ddcb;font-size:15px;wrap:word-wrap;}
                                if root.progress!="":Text{text:root.progress;color:#b4cec6;font-size:14px;wrap:word-wrap;}
                                if root.incomplete:Control{label:root.zh?"补齐资源":"Retry missing files";tapped=>{root.action(15,false);}}
                                HorizontalLayout{
                                    padding-top:9px;padding-bottom:7px;spacing:8px;
                                    Control {primary:true;label:root.next-text;tapped=>{root.action(3,false);root.panel=0;}}
                                    Control {label:root.zh?"更换声景":"Soundscapes";tapped=>{root.panel=1;}}
                                }
                                for opt[i] in root.options:Control {
                                    listing:true;forward:opt.choices.length>2;label:opt.name;value:opt.value;tapped=>{root.open-option(i);}
                                }
                                if root.imports:Control {listing:true;forward:true;label:root.mobile?(root.zh?"从设备导入":"Import audio"):(root.zh?"本地音频文件夹":"Local audio folder");tapped=>{root.action(8,false);}}
                                Text {text:root.zh?"播放器":"Player";height:34px;vertical-alignment:bottom;font-size:14px;color:#a8c5b7;}
                                Control {
                                    listing:true;forward:true;
                                    label:root.zh?"定时关闭":"Sleep timer";
                                    value:root.minutes>0 ? (root.zh?"剩余 "+root.minutes+" 分钟":root.minutes+" min left") : (root.zh?"关":"Off");
                                    tapped=>{root.panel=8;}
                                }
                                if root.mobile:Control{listing:true;forward:true;label:root.zh?"屏幕常亮":"Stay awake";value:root.active?"":(root.zh?"播放时可用":"While playing");available:root.active;tapped=>{root.panel=10;}}
                                if !root.mobile:Control{listing:true;label:root.full-screen?(root.zh?"退出全屏":"Exit fullscreen"):(root.zh?"全屏":"Fullscreen");value:"F11";tapped=>{root.full-screen=!root.full-screen;root.panel=0;}}
                                if root.tray:Control{listing:true;label:root.zh?"关闭到托盘":"Close to tray";value:root.keep-open?(root.zh?"开":"On"):(root.zh?"关":"Off");tapped=>{root.keep-open=!root.keep-open;root.action(10,root.keep-open);}}
                                Control {listing:true;label:root.zh?"启动时播放":"Play on launch";value:root.auto-open?(root.zh?"开":"On"):(root.zh?"关":"Off");tapped=>{root.auto-open=!root.auto-open;root.action(11,root.auto-open);}}
                                Control {listing:true;label:root.zh?"语言":"Language";value:root.zh?"简体中文":"English";tapped=>{root.action(7,!root.zh);}}
                                Control {listing:true;forward:true;label:root.zh?"关于":"About";tapped=>{root.panel=4;}}
                                Control {ghost:true;label:root.zh?"停止播放":"Stop playback";tapped=>{root.action(12,false);root.panel=1;}}
                            }
                            if root.page==8:VerticalLayout{
                                spacing:10px;
                                Text{
                                    text:root.zh?"从现在开始计时，暂停和曲间留白也算在内。最后 10 秒渐弱。":"The timer includes pauses and quiet intervals. Audio fades over the last 10 seconds.";
                                    color:#c7ddcb;font-size:15px;wrap:word-wrap;
                                }
                                if root.minutes>0:Control{primary:true;label:root.zh?"取消定时 · 剩余 "+root.minutes+" 分钟":"Cancel · "+root.minutes+" min left";tapped=>{root.sleep(0);root.panel=2;}}
                                for n in [15,30,45,60,90,120]:Control{
                                    listing:true;label:root.zh?n+" 分钟":n+" min";tapped=>{root.sleep(n);root.panel=2;}
                                }
                            }
                            if root.page==9:VerticalLayout{
                                spacing:3px;
                                for item[i] in root.options[root.option-index].choices:Control{
                                    listing:true;chosen:i==root.options[root.option-index].selected;label:item;
                                    selection-label:root.zh?"已选择":"Selected";
                                    tapped=>{root.pick(root.option-index,i);root.panel=2;}
                                }
                            }
                            if root.page==10:VerticalLayout{
                                spacing:12px;
                                Text{
                                    text:root.zh?"仅在播放时保持屏幕常亮，并调低本窗口亮度。轻触屏幕即可退出。":"Keep this screen awake at low brightness during playback. Tap anywhere to return.";
                                    color:#c7ddcb;font-size:15px;wrap:word-wrap;
                                }
                                Control{primary:true;available:root.active;label:root.zh?"纯黑":"Black screen";tapped=>{root.start-dim(false);}}
                                Control{available:root.active;label:root.zh?"低亮曲名":"Dim track title";tapped=>{root.start-dim(true);}}
                                Text{text:root.zh?"曲名每分钟换一次位置。需要省电时，可以直接锁屏收听。":"The title moves once a minute. Lock your screen to save power.";wrap:word-wrap;color:#abc7bc;font-size:14px;}
                            }
                            if root.page==3:VerticalLayout{
                                spacing:14px;
                                Level {label:root.zh?"总音量":"Master";amount:root.mix;adjust(n)=>{root.levels(false,n);}}
                                Level {label:root.zh?"环境音":"Effects";amount:root.ambient;adjust(n)=>{root.levels(true,n);}}
                            }
                            if root.page==4:VerticalLayout{
                                spacing:12px;
                                Text{text:"IGMP  "+root.build;color:#f4d39a;font-size:20px;}
                                Text{text:root.zh?"沉浸式游戏音乐播放器。声景由社区独立维护，游戏及音乐权利归各自权利人所有。":"Immersive Game Music Player. Independent community soundscapes. Game and music rights belong to their respective owners.";wrap:word-wrap;color:#f0ead6;font-size:16px;}
                                if root.attribution!="":Text{text:root.attribution;wrap:word-wrap;color:#e0e7d7;font-size:14px;}
                                Text{text:root.zh?"诊断日志只保存在本机。":"Diagnostics stay on this device.";wrap:word-wrap;color:#c5dac7;}
                                Control {label:root.zh?"项目主页":"Project page";tapped=>{root.action(13,false);}}
                                Control {label:"GPL-3.0-only";tapped=>{root.panel=7;}}
                                // Slint chooses its own text color from the system palette.
                                Rectangle {
                                    height:116px;
                                    background:Palette.color-scheme==ColorScheme.dark ? #162628 : #f4f0e3;
                                    AboutSlint {width:parent.width;height:parent.height;}
                                }
                            }
                            if root.page==7:Text{text:root.license;wrap:word-wrap;color:#e0e7d7;font-size:14px;}
                            if root.page==5:VerticalLayout{
                                spacing:root.compact-dialog ? 4px : 14px;
                                Text{text:root.terms-title;wrap:word-wrap;color:#f4d098;font-size:18px;}
                                Text{text:root.terms;wrap:word-wrap;color:#f9f0dd;font-size:16px;}
                                for url[i] in root.links:Control {label:url;link:true;tapped=>{root.link(i);}}
                            }
                            if root.page==6:VerticalLayout{
                                spacing:root.compact-dialog ? 4px : 14px;
                                Text{text:root.confirm-name;wrap:word-wrap;color:#f4d098;font-size:18px;}
                                Text{
                                    text:root.confirm-kind==2
                                        ? (root.zh?"恢复上次切换前的版本、设置和存档。":"Return to the version, settings and saved progress you had before the last switch.")
                                        : (root.zh?"安装可用的最新版本，保留兼容的设置和进度。":"Install the latest available version and keep compatible settings and progress.");
                                    wrap:word-wrap;color:#f9f0dd;
                                }
                                Text{text:root.zh?"准备失败时会保留当前版本。":"If setup fails, this version stays.";wrap:word-wrap;color:#bfd1c6;font-size:15px;}
                            }
                        }
                    }
                    if root.dialog:HorizontalLayout {
                        height:48px;spacing:8px;
                        Control{ghost:true;width:root.width<370px?76px:100px;label:root.page==5?(root.zh?"暂不使用":"Not now"):(root.zh?"取消":"Cancel");tapped=>{root.back();}}
                        Control{primary:true;label:root.page==5?(root.zh?"同意并播放":"Agree and play"):(root.zh?"确认并播放":"Confirm and play");
                            tapped=>{if(root.page==5){root.confirm();}else{root.choose(root.confirm-row,root.confirm-kind);root.confirm-kind=0;}}}
                    }
                }
            }
        }
        if root.dim && !root.hidden:Rectangle {background:#000;
            if root.dim-title:Text {
                width:min(root.safe-width - 48px,480px);height:34px;
                x:root.mid - self.width/2 + (mod(root.drift*5,7) - 3)*4px;
                y:root.top-safe+(root.safe-height - self.height)*(0.14+mod(3*root.drift+3,7)*0.12);
                text:root.track;color:#786f60;font-size:16px;horizontal-alignment:center;vertical-alignment:center;overflow:elide;
            }
            TouchArea {clicked=>{root.end-dim();}}
        }
    }
}
