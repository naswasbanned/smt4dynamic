//! Authoritative RAM-driven single-screen layout & opacity controller for SMT IV (USA).
//!
//! Instead of guessing from resident background processes (which stay alive across scenes
//! and cause false positives), this reads SMT IV's two authoritative engine state structs:
//!
//! 1. `AsdSequence` singleton at `0x004E3F4C` (verified from `f_00109624`, `f_00118270`,
//!    and `f_002C59B8`, backed by the 25-entry sequence table at `0x00446E00`):
//!    - `+0x08` (`0x004E3F54`): `current_seq: i32` (0..24 = active game scene, -1 = none)
//!    - `+0x0C` (`0x004E3F58`): `next_seq: i32`    (pending scene during transition, -1 = none)
//!
//! 2. `MessageManager` singleton at `0x0043E188` (verified from `MESS_D` `f_0010A954`
//!    and `MESS_U` `f_00114374`):
//!    - `+0x04`: `win_top`    (`MESS_U`: top-screen dialog box; `+0x08` visible, `+0x83` hidden)
//!    - `+0x08`: `win_choice` (`MESS_D`: bottom-screen choice box; `+0x08` visible, `+0x83` hidden)
//!
//! Set `SMT4_AUDIT=1` when launching to display the live Sequence ID, message flags,
//! and active layout state in the corner + log transitions to stderr.

use zakuro::{DynamicScreen, GameOverlay, Memory, OverlayContext, OverlayText};

/// `AsdSequence` singleton in `.bss` (`0x004E3F4C`).
const SEQ_CURRENT_ADDR: u32 = 0x004E3F54; // AsdSequence + 0x08
const SEQ_NEXT_ADDR: u32 = 0x004E3F58;    // AsdSequence + 0x0C

/// `MessageManager` singleton in `.data` (`0x0043E188`).
const MSG_MGR: u32 = 0x0043E188;
const WIN_VISIBLE_OFF: u32 = 0x08;
const WIN_MODE_OFF: u32 = 0x09;
const WIN_HIDDEN_OFF: u32 = 0x83;

/// Snappy exponential smoothing (~55ms glide at 60 Hz).
const LERP_SPEED: f32 = 0.45;

/// Minimum bottom-screen PICA200 draw count during a Cutscene (`2dEvent`/`EventView`)
/// to recognize an embedded interactive bottom-screen UI such as New Game's Name Entry
/// keyboard (`~27 draws`), while ignoring blank/fade cutscenes (`0..2 draws`).
const CUTSCENE_UI_DRAWS: u32 = 6;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scenario {
    Boot,
    /// Title / ATLUS logo / Intro FMV (seq 1):
    /// ATLUS logo & Intro FMV stay 100% fullscreen; once the bottom Title menu draws,
    /// Overlay floats it bottom-right and Dynamic Split cleanly shrinks Top left.
    Title,
    /// Dialog box open without choices -> hide second screen for full conversation focus.
    Conversation,
    /// Dialog choice list open on bottom screen -> popup (Overlay) or split right (Dynamic Split).
    Choice,
    /// Full-screen 2D/3D cutscenes & credits (seq 2, 4, 19).
    Cutscene,
    /// Dual-panel interactive menus (Camp, Shop, Cathedral/Fusion, Mikado, Terminal, Quest, Name, Save/Load).
    Menu,
    /// Combat & demon negotiation (seq 5).
    Battle,
    /// 3D Dungeon, Tokyo Overworld, Departure/Room (seq 6, 8, 9, 20).
    Explore,
}

#[derive(Debug, Clone, Copy)]
struct TargetPose {
    top: [f32; 4],
    bottom_visible: bool,
    bottom_x: f32,
    bottom_y: f32,
    bottom_h: f32,
    bottom_max_w: f32,
    opacity: f32,
    dark_fade: f32,
}

impl TargetPose {
    const FULLSCREEN_ONLY: TargetPose = TargetPose {
        top: [0.0, 0.0, 1.0, 1.0],
        bottom_visible: false,
        bottom_x: 1.0,
        bottom_y: 0.50,
        bottom_h: 0.34,
        bottom_max_w: 0.32,
        opacity: 0.0,
        dark_fade: 0.0,
    };
}

impl Scenario {
    pub fn label(self, split_mode: bool) -> &'static str {
        if split_mode {
            match self {
                Scenario::Boot => "Boot (Fullscreen)",
                Scenario::Title => "Title (Dynamic Split)",
                Scenario::Conversation => "Conversation (Fullscreen)",
                Scenario::Choice => "Dialog Choice (Split)",
                Scenario::Cutscene => "Cutscene (Fullscreen)",
                Scenario::Menu => "Menu (Split)",
                Scenario::Battle => "Battle (Split)",
                Scenario::Explore => "Explore (Split)",
            }
        } else {
            match self {
                Scenario::Boot => "Boot",
                Scenario::Title => "Title (Fullscreen)",
                Scenario::Conversation => "Conversation (Dialog Focus)",
                Scenario::Choice => "Dialog Choice (Popup)",
                Scenario::Cutscene => "Cutscene (Hidden)",
                Scenario::Menu => "Menu (Bottom Priority)",
                Scenario::Battle => "Battle (Bottom-Left)",
                Scenario::Explore => "Explore (Right-Center)",
            }
        }
    }

    /// Overlay RAM mode: top screen ALWAYS stays 100% fullscreen (never shrinks/splits),
    /// with a smart floating bottom overlay that hides automatically during cutscenes/conversation.
    fn pose_overlay(self, bottom_active: bool) -> TargetPose {
        match self {
            Scenario::Boot | Scenario::Cutscene | Scenario::Conversation => TargetPose {
                dark_fade: 0.50,
                bottom_y: 0.30,
                ..TargetPose::FULLSCREEN_ONLY
            },
            Scenario::Title => {
                if !bottom_active {
                    TargetPose::FULLSCREEN_ONLY
                } else {
                    TargetPose {
                        top: [0.0, 0.0, 1.0, 1.0],
                        bottom_visible: true,
                        bottom_x: 1.0,
                        bottom_y: 0.88,
                        bottom_h: 0.40,
                        bottom_max_w: 0.35,
                        opacity: 0.94,
                        dark_fade: 0.55,
                    }
                }
            }
            Scenario::Choice => TargetPose {
                // Whole 4:3 choice screen in Upper-Right, completely above the white dialog box.
                top: [0.0, 0.0, 1.0, 1.0],
                bottom_visible: true,
                bottom_x: 1.0,
                bottom_y: 0.12,
                bottom_h: 0.38,
                bottom_max_w: 0.34,
                opacity: 0.96,
                dark_fade: 0.25,
            },
            Scenario::Explore => TargetPose {
                // Whole 4:3 bottom screen at Right-Center (well above bottom dialogue/choice area).
                top: [0.0, 0.0, 1.0, 1.0],
                bottom_visible: true,
                bottom_x: 1.0,
                bottom_y: 0.28,
                bottom_h: 0.34,
                bottom_max_w: 0.30,
                opacity: 0.88,
                dark_fade: 0.55,
            },
            Scenario::Battle => TargetPose {
                // Whole 4:3 bottom screen in the empty Bottom-Left floor space.
                top: [0.0, 0.0, 1.0, 1.0],
                bottom_visible: true,
                bottom_x: 0.0,
                bottom_y: 1.0,
                bottom_h: 0.39,
                bottom_max_w: 0.34,
                opacity: 0.94,
                dark_fade: 0.42,
            },
            Scenario::Menu => TargetPose {
                // Pure overlay: Top stays 100% fullscreen; Bottom floats crisply on the right
                // (never shrinks Top into a split — use Dynamic Split mode for side-by-side).
                top: [0.0, 0.0, 1.0, 1.0],
                bottom_visible: true,
                bottom_x: 1.0,
                bottom_y: 0.50,
                bottom_h: 0.72,
                bottom_max_w: 0.45,
                opacity: 0.95,
                dark_fade: 0.12,
            },
        }
    }

    /// Dynamic Split RAM mode (non-overlapping):
    /// - Fullscreen 100% when bottom screen isn't needed (Boot, ATLUS logo/FMV, Cutscene, Conversation).
    /// - Clean non-overlapping side-by-side split whenever bottom screen is needed:
    ///   Top shrinks smoothly to the left, solid Bottom enters on the right (`top[0]+top[2]+bottom_max_w+0.012 <= 0.988`).
    fn pose_split(self, bottom_active: bool) -> TargetPose {
        match self {
            Scenario::Boot | Scenario::Cutscene | Scenario::Conversation => TargetPose::FULLSCREEN_ONLY,
            Scenario::Title => {
                if !bottom_active {
                    TargetPose::FULLSCREEN_ONLY
                } else {
                    TargetPose {
                        top: [0.012, 0.04, 0.58, 0.92],
                        bottom_visible: true,
                        bottom_x: 1.0,
                        bottom_y: 0.50,
                        bottom_h: 0.78,
                        bottom_max_w: 0.38,
                        opacity: 1.0,
                        dark_fade: 0.0,
                    }
                }
            }
            Scenario::Explore => TargetPose {
                // 3D Dungeon / Overworld: Top 65% left, Minimap 31% right (+1.6% clean gutter)
                top: [0.012, 0.03, 0.65, 0.94],
                bottom_visible: true,
                bottom_x: 1.0,
                bottom_y: 0.50,
                bottom_h: 0.74,
                bottom_max_w: 0.31,
                opacity: 1.0,
                dark_fade: 0.0,
            },
            Scenario::Battle => TargetPose {
                // Combat: Top 56% left, Battle commands & party status 40% right (+1.6% clean gutter)
                top: [0.012, 0.04, 0.56, 0.92],
                bottom_visible: true,
                bottom_x: 1.0,
                bottom_y: 0.50,
                bottom_h: 0.80,
                bottom_max_w: 0.40,
                opacity: 1.0,
                dark_fade: 0.0,
            },
            Scenario::Choice => TargetPose {
                // Dialog choice: Top 61% left (dialog text fully visible), Choice list 35% right
                top: [0.012, 0.04, 0.61, 0.92],
                bottom_visible: true,
                bottom_x: 1.0,
                bottom_y: 0.50,
                bottom_h: 0.76,
                bottom_max_w: 0.35,
                opacity: 1.0,
                dark_fade: 0.0,
            },
            Scenario::Menu => TargetPose {
                // Mikado navigation, Name Entry, Event UI & Menus: Top stays larger (56% left)
                // so the player focuses on main artwork/dialogue while Bottom (40% right) stays crisp.
                top: [0.012, 0.04, 0.56, 0.92],
                bottom_visible: true,
                bottom_x: 1.0,
                bottom_y: 0.50,
                bottom_h: 0.80,
                bottom_max_w: 0.40,
                opacity: 1.0,
                dark_fade: 0.0,
            },
        }
    }

    fn pose(self, split_mode: bool, bottom_active: bool) -> TargetPose {
        if split_mode {
            self.pose_split(bottom_active)
        } else {
            self.pose_overlay(bottom_active)
        }
    }
}

/// Human-readable name of each official SMT IV `AsdSequence` ID (`0x00446E00`).
pub fn seq_name(seq: i32) -> &'static str {
    match seq {
        0 => "StartMenu",
        1 => "Title",
        2 => "2dEvent",
        3 => "Camp",
        4 => "EventView",
        5 => "Battle",
        6 => "DungeonMap",
        7 => "ModelTrans",
        8 => "OverworldMap",
        9 => "Depart",
        10 => "Shop",
        11 => "NameEntry",
        12 => "Cathedral",
        13 => "Terminal",
        14 => "MikadoMenu",
        15 => "SoundTest",
        16 => "QuestCenter",
        17 => "SaveThread",
        18 => "SubTrans",
        19 => "StaffRoll",
        20 => "OnesRoom",
        21 => "ClearSave",
        22 => "SaveLoad",
        23 => "DLC",
        24 => "BootInit",
        _ => "None",
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct MsgState {
    pub dialog_open: bool,
    pub choice_open: bool,
    pub top_raw: (u8, u8, u8),
    pub choice_raw: (u8, u8, u8),
}

fn valid_ram_ptr(addr: u32) -> bool {
    (0x0010_0000..0x4000_0000).contains(&addr) && (addr & 3) == 0
}

fn read_u8(memory: &mut Memory, addr: u32) -> u8 {
    let mut b = [0u8; 1];
    memory.read_bytes(addr, &mut b);
    b[0]
}

fn read_msg_state(memory: &mut Memory) -> MsgState {
    let mut out = MsgState::default();

    let win_top = memory.peek32(MSG_MGR + 0x04);
    if valid_ram_ptr(win_top) {
        let vis = read_u8(memory, win_top + WIN_VISIBLE_OFF);
        let mode = read_u8(memory, win_top + WIN_MODE_OFF);
        let hid = read_u8(memory, win_top + WIN_HIDDEN_OFF);
        out.top_raw = (vis, mode, hid);
        out.dialog_open = vis != 0 && hid == 0;
    }

    let win_choice = memory.peek32(MSG_MGR + 0x08);
    if valid_ram_ptr(win_choice) {
        let vis = read_u8(memory, win_choice + WIN_VISIBLE_OFF);
        let mode = read_u8(memory, win_choice + WIN_MODE_OFF);
        let hid = read_u8(memory, win_choice + WIN_HIDDEN_OFF);
        out.choice_raw = (vis, mode, hid);
        out.choice_open = vis != 0 && hid == 0;
    }

    out
}

fn read_sequence(memory: &mut Memory) -> (i32, i32) {
    let cur = memory.peek32(SEQ_CURRENT_ADDR) as i32;
    let next = memory.peek32(SEQ_NEXT_ADDR) as i32;
    (cur, next)
}

/// Maps the official SMT IV `AsdSequence` ID + `MessageManager` flags + bottom-screen
/// draw activity to a single-screen Scenario.
pub fn classify(seq: i32, msg: MsgState, bottom_draws: u32, cutscene_ui_active: bool) -> Scenario {
    // Note: seq == 0 is also `.bss` zero before BootInit runs, so treat it as Boot.
    let base = match seq {
        1 => Scenario::Title,
        2 | 4 | 19 => Scenario::Cutscene,
        3 | 10 | 11 | 12 | 13 | 14 | 15 | 16 | 17 | 21 | 22 | 23 => Scenario::Menu,
        5 => Scenario::Battle,
        6 | 8 | 9 | 20 => Scenario::Explore,
        _ => Scenario::Boot,
    };

    if base == Scenario::Menu {
        return Scenario::Menu;
    }

    // While the Title menu is actively drawn on the bottom screen (New Game / Load Game),
    // never let top-screen confirmation prompts (`MESS_U`) hide the bottom screen.
    if base == Scenario::Title && bottom_draws > 0 {
        return Scenario::Title;
    }

    // Dialog choice lists always open the Choice layout.
    if msg.choice_open {
        return Scenario::Choice;
    }

    // Embedded interactive UI inside an Event/Cutscene (e.g. New Game's Name Entry keyboard
    // runs inside `seq=4 EventView` with ~27 bottom draws): show the solid Menu split so the
    // player can see and use the bottom screen even when a top prompt box is open.
    if base == Scenario::Cutscene && cutscene_ui_active {
        return Scenario::Menu;
    }

    // Outside dual-panel menus & interactive event UIs, plain dialog boxes hide the second
    // screen for full conversation focus.
    if msg.dialog_open {
        return Scenario::Conversation;
    }

    base
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn lerp_rect(a: [f32; 4], b: [f32; 4], t: f32) -> [f32; 4] {
    [
        lerp(a[0], b[0], t),
        lerp(a[1], b[1], t),
        lerp(a[2], b[2], t),
        lerp(a[3], b[3], t),
    ]
}

pub struct SingleScreen {
    state: Scenario,
    /// True once boot has progressed past initial BootInit/SaveLoad check into Title or gameplay.
    boot_finished: bool,
    /// Consecutive frames with interactive bottom-screen draws (`>= CUTSCENE_UI_DRAWS`) during a cutscene.
    cutscene_ui_on_frames: u8,
    /// Consecutive frames with blank bottom screen (`< CUTSCENE_UI_DRAWS`) during a cutscene.
    cutscene_ui_off_frames: u8,
    /// Debounced flag: true when a Cutscene (`2dEvent`/`EventView`) is showing interactive bottom UI.
    cutscene_ui_active: bool,
    cur_top: [f32; 4],
    cur_bx: f32,
    cur_by: f32,
    cur_bh: f32,
    cur_bmax_w: f32,
    cur_opacity: f32,
    cur_dark_fade: f32,
    audit: bool,
    last_logged: String,
}

impl Default for SingleScreen {
    fn default() -> Self {
        let p = TargetPose::FULLSCREEN_ONLY;
        Self {
            state: Scenario::Boot,
            boot_finished: false,
            cutscene_ui_on_frames: 0,
            cutscene_ui_off_frames: 0,
            cutscene_ui_active: false,
            cur_top: p.top,
            cur_bx: p.bottom_x,
            cur_by: p.bottom_y,
            cur_bh: p.bottom_h,
            cur_bmax_w: p.bottom_max_w,
            cur_opacity: 0.0,
            cur_dark_fade: 0.0,
            audit: std::env::var_os("SMT4_AUDIT").is_some(),
            last_logged: String::new(),
        }
    }
}

impl SingleScreen {
    pub fn update(&mut self, memory: &mut Memory, ctx: OverlayContext) -> (DynamicScreen, bool, Option<String>, Option<String>) {
        let (cur_seq, next_seq) = read_sequence(memory);
        let effective_seq = if (0..=24).contains(&cur_seq) {
            cur_seq
        } else if (0..=24).contains(&next_seq) {
            next_seq
        } else {
            -1
        };
        if effective_seq > 0 && effective_seq != 24 && effective_seq != 22 {
            self.boot_finished = true;
        }

        let msg = read_msg_state(memory);
        let bottom_active = ctx.bottom_draws > 0;

        // Debounce embedded interactive bottom-screen UI during Cutscene sequences (`2dEvent`/`EventView`)
        // so 1-frame stale framebuffers on scene entry never flicker, while Name Entry / interactive
        // event screens open cleanly within ~50ms.
        let in_cutscene_seq = matches!(effective_seq, 2 | 4 | 19);
        if in_cutscene_seq {
            if ctx.bottom_draws >= CUTSCENE_UI_DRAWS {
                self.cutscene_ui_on_frames = self.cutscene_ui_on_frames.saturating_add(1);
                self.cutscene_ui_off_frames = 0;
                if self.cutscene_ui_on_frames >= 3 {
                    self.cutscene_ui_active = true;
                }
            } else {
                self.cutscene_ui_off_frames = self.cutscene_ui_off_frames.saturating_add(1);
                self.cutscene_ui_on_frames = 0;
                if self.cutscene_ui_off_frames >= 6 {
                    self.cutscene_ui_active = false;
                }
            }
        } else {
            self.cutscene_ui_on_frames = 0;
            self.cutscene_ui_off_frames = 0;
            self.cutscene_ui_active = false;
        }

        let mut detected = classify(effective_seq, msg, ctx.bottom_draws, self.cutscene_ui_active);

        // During early boot, SMT IV runs seq=22 (SaveLoad) on a blank screen to check save data;
        // keep 100% fullscreen until bottom actually draws or boot completes.
        if !self.boot_finished && detected == Scenario::Menu && !bottom_active {
            detected = Scenario::Boot;
        }

        let mut notice = None;
        if detected != self.state {
            self.state = detected;
            if self.audit {
                let summary = format!(
                    "mode={} state={:?} seq={}({}) next={} bdraws={} top={:?} choice={:?}",
                    if ctx.split_mode { "Split" } else { "Overlay" },
                    self.state,
                    effective_seq,
                    seq_name(effective_seq),
                    next_seq,
                    ctx.bottom_draws,
                    msg.top_raw,
                    msg.choice_raw,
                );
                eprintln!("[smt4-audit] -> {summary}");
                self.last_logged = summary;
            }
            if !matches!(self.state, Scenario::Boot | Scenario::Title) {
                notice = Some(format!("Auto HUD: {}", self.state.label(ctx.split_mode)));
            }
        } else if self.audit {
            let summary = format!(
                "mode={} state={:?} seq={}({}) bdraws={} top={:?} choice={:?}",
                if ctx.split_mode { "Split" } else { "Overlay" },
                self.state,
                effective_seq,
                seq_name(effective_seq),
                ctx.bottom_draws,
                msg.top_raw,
                msg.choice_raw,
            );
            if summary != self.last_logged {
                eprintln!("[smt4-audit] {summary}");
                self.last_logged = summary;
            }
        }

        let tgt = if ctx.hide_bottom {
            TargetPose::FULLSCREEN_ONLY
        } else {
            self.state.pose(ctx.split_mode, bottom_active)
        };

        // In Dynamic Split mode, coordinate top-resize and bottom-opacity speeds so the two
        // screens never clip/overlap even mid-transition:
        // - Entering split: top shrinks slightly faster so the right slot clears first.
        // - Exiting to fullscreen: bottom fades out faster before top expands over it.
        let (top_speed, opacity_speed) = if ctx.split_mode {
            if tgt.bottom_visible {
                (0.52, 0.36)
            } else {
                (0.40, 0.65)
            }
        } else {
            (LERP_SPEED, LERP_SPEED)
        };

        self.cur_top = lerp_rect(self.cur_top, tgt.top, top_speed);
        self.cur_opacity = lerp(self.cur_opacity, tgt.opacity, opacity_speed);
        self.cur_dark_fade = lerp(self.cur_dark_fade, tgt.dark_fade, LERP_SPEED);

        if tgt.bottom_visible {
            if self.cur_opacity < 0.04 {
                self.cur_bx = tgt.bottom_x;
                self.cur_by = tgt.bottom_y;
                self.cur_bh = tgt.bottom_h;
                self.cur_bmax_w = tgt.bottom_max_w;
            } else {
                self.cur_bx = lerp(self.cur_bx, tgt.bottom_x, LERP_SPEED);
                self.cur_by = lerp(self.cur_by, tgt.bottom_y, LERP_SPEED);
                self.cur_bh = lerp(self.cur_bh, tgt.bottom_h, LERP_SPEED);
                self.cur_bmax_w = lerp(self.cur_bmax_w, tgt.bottom_max_w, LERP_SPEED);
            }
        }

        let dynamic = DynamicScreen {
            top: self.cur_top,
            bottom_visible: self.cur_opacity > 0.01,
            bottom_x: self.cur_bx,
            bottom_y: self.cur_by,
            bottom_h: self.cur_bh,
            bottom_max_w: self.cur_bmax_w,
            bottom_opacity: self.cur_opacity,
            bottom_dark_fade: self.cur_dark_fade,
        };

        let audit_corner = if self.audit {
            Some(format!(
                "[{} | {}] seq={}({}) bd={} msg=({}/{}) ch=({}/{})",
                if ctx.split_mode { "SPLIT" } else { "OVERLAY" },
                self.state.label(ctx.split_mode),
                effective_seq,
                seq_name(effective_seq),
                ctx.bottom_draws,
                msg.top_raw.0,
                msg.top_raw.1,
                msg.choice_raw.0,
                msg.choice_raw.1,
            ))
        } else {
            None
        };

        (dynamic, true, audit_corner, notice)
    }
}

/// Combines Alignment overlay + RAM-driven SingleScreen auto controller.
#[derive(Default)]
pub struct CombinedOverlay {
    alignment: crate::alignment::Alignment,
    single: SingleScreen,
}

impl GameOverlay for CombinedOverlay {
    fn frame(&mut self, memory: &mut Memory) -> OverlayText {
        self.frame_with_context(memory, OverlayContext::default())
    }

    fn frame_with_context(&mut self, memory: &mut Memory, ctx: OverlayContext) -> OverlayText {
        let mut text = self.alignment.frame(memory);
        let (dynamic, force_dynamic, audit_corner, auto_notice) = self.single.update(memory, ctx);
        text.dynamic = Some(dynamic);
        text.force_dynamic = force_dynamic;
        if let Some(audit) = audit_corner {
            text.corner = Some(match text.corner {
                Some(align) => format!("{align}  |  {audit}"),
                None => audit,
            });
        }
        if text.notice.is_none() {
            text.notice = auto_notice;
        }
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_all_official_smt4_sequences() {
        let none = MsgState::default();
        let dialog = MsgState { dialog_open: true, ..none };
        let choice = MsgState { dialog_open: true, choice_open: true, ..none };

        assert_eq!(classify(-1, none, 0, false), Scenario::Boot);
        assert_eq!(classify(0, none, 0, false), Scenario::Boot);       // uninitialized .bss before BootInit
        assert_eq!(classify(24, none, 0, false), Scenario::Boot);      // jyoucyu BootInit
        assert_eq!(classify(1, none, 0, false), Scenario::Title);      // titleMain (ATLUS logo / FMV / Title)
        assert_eq!(classify(2, none, 0, false), Scenario::Cutscene);   // 2dEvent (blank bottom)
        assert_eq!(classify(4, none, 0, false), Scenario::Cutscene);   // EventView (blank bottom)
        assert_eq!(classify(19, none, 0, false), Scenario::Cutscene);  // StaffRoll
        assert_eq!(classify(5, none, 20, false), Scenario::Battle);    // btlMain (NEVER misclassified as Menu!)
        assert_eq!(classify(6, none, 20, false), Scenario::Explore);   // mapMain (3D dungeon)
        assert_eq!(classify(8, none, 20, false), Scenario::Explore);   // lmapMain (Tokyo overworld)
        assert_eq!(classify(3, none, 40, false), Scenario::Menu);      // Camp
        assert_eq!(classify(10, none, 40, false), Scenario::Menu);     // Shop
        assert_eq!(classify(11, none, 40, false), Scenario::Menu);     // NameEntry
        assert_eq!(classify(12, none, 40, false), Scenario::Menu);     // Cathedral / Fusion
        assert_eq!(classify(13, none, 40, false), Scenario::Menu);     // Terminal
        assert_eq!(classify(14, none, 40, false), Scenario::Menu);     // MikadoMenu
        assert_eq!(classify(16, none, 40, false), Scenario::Menu);     // QuestCenter
        assert_eq!(classify(22, none, 24, false), Scenario::Menu);     // SaveLoad

        // Title menu prompts keep Title active (never hidden as Conversation!)
        assert_eq!(classify(1, dialog, 200, false), Scenario::Title);

        // Embedded interactive UI inside Cutscene (e.g. New Game Name Entry inside seq=4 EventView)
        // shows Menu layout even if a top-screen prompt box is open!
        assert_eq!(classify(4, none, 27, true), Scenario::Menu);
        assert_eq!(classify(4, dialog, 27, true), Scenario::Menu);
        assert_eq!(classify(2, dialog, 27, true), Scenario::Menu);

        // Dialog box without choices -> Conversation (hides 2nd screen) during gameplay & blank cutscenes
        assert_eq!(classify(5, dialog, 20, false), Scenario::Conversation);
        assert_eq!(classify(6, dialog, 20, false), Scenario::Conversation);
        assert_eq!(classify(4, dialog, 0, false), Scenario::Conversation);
        // Full menus keep Menu layout stable even if confirmation dialog opens
        assert_eq!(classify(10, dialog, 40, false), Scenario::Menu);

        // Choice box -> Choice popup / split during Battle, Explore, and Cutscene
        assert_eq!(classify(5, choice, 20, false), Scenario::Choice);
        assert_eq!(classify(6, choice, 20, false), Scenario::Choice);
        assert_eq!(classify(4, choice, 20, true), Scenario::Choice);
    }

    #[test]
    fn overlay_mode_always_keeps_top_fullscreen() {
        for scenario in [
            Scenario::Boot,
            Scenario::Title,
            Scenario::Conversation,
            Scenario::Choice,
            Scenario::Cutscene,
            Scenario::Menu,
            Scenario::Battle,
            Scenario::Explore,
        ] {
            for bottom_active in [false, true] {
                let p = scenario.pose(false, bottom_active);
                assert_eq!(
                    p.top,
                    [0.0, 0.0, 1.0, 1.0],
                    "Overlay mode must NEVER shrink/split top screen for {scenario:?}"
                );
            }
        }
    }

    #[test]
    fn split_mode_never_overlaps_and_stays_fullscreen_when_bottom_unused() {
        // Unused bottom scenarios must be 100% fullscreen with hidden bottom
        for (scenario, bottom_active) in [
            (Scenario::Boot, false),
            (Scenario::Boot, true),
            (Scenario::Cutscene, true),
            (Scenario::Conversation, true),
            (Scenario::Title, false), // ATLUS logo / Intro FMV
        ] {
            let p = scenario.pose(true, bottom_active);
            assert_eq!(p.top, [0.0, 0.0, 1.0, 1.0], "{scenario:?} should be fullscreen");
            assert!(!p.bottom_visible, "{scenario:?} should hide bottom");
            assert_eq!(p.opacity, 0.0);
        }

        // Active split scenarios must be solid, non-overlapping, with >= 1% gutter
        for scenario in [
            Scenario::Title,
            Scenario::Explore,
            Scenario::Battle,
            Scenario::Choice,
            Scenario::Menu,
        ] {
            let p = scenario.pose(true, true);
            assert!(p.bottom_visible, "{scenario:?} should show bottom");
            assert_eq!(p.opacity, 1.0, "{scenario:?} split should be solid");
            assert_eq!(p.dark_fade, 0.0, "{scenario:?} split should not dark-fade");
            assert!(
                p.top[2] > p.bottom_max_w,
                "{scenario:?} in Dynamic Split must keep main (top) screen larger than bottom: top_w={}, bottom_max_w={}",
                p.top[2],
                p.bottom_max_w
            );
            let top_right = p.top[0] + p.top[2];
            let bottom_left_min = 1.0 - 0.012 - p.bottom_max_w;
            assert!(
                bottom_left_min - top_right >= 0.010,
                "{scenario:?} overlap risk: top_right={top_right:.3}, bottom_left_min={bottom_left_min:.3}"
            );
        }
    }
}
