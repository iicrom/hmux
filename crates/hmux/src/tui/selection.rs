use crate::tui::state::{LogFilter, PaneTarget, SidebarFilter};
use crate::tui::theme::Theme;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Style;
use unicode_width::UnicodeWidthStr;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SelectablePane {
    PrimaryChat,
    SecondaryChat,
    LogDrawer,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScrollTarget {
    PrimaryChat,
    SecondaryChat,
    Sidebar,
    LogDrawer,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HitTarget {
    TopToggleSidebar,
    TopCommandPalette,
    TopApprovalCenter,
    TopToggleSplit,
    TopSwapPanes,
    TopToggleLogs,
    TopQuota,
    TopAgentsConfig,
    TopToggleMouse,
    TopToggleTheme,
    TopHistory,
    TopNewSession,

    SidebarSearch,
    SidebarFilter(SidebarFilter),
    SidebarSelectSession(String),
    SidebarSplitSession(String),
    SidebarStopSession(String),
    SidebarCloseSession(String),
    SidebarQuickAgent(String),

    SidebarResizeHandle,
    SplitResizeHandle,
    DrawerResizeHandle,

    PaneFocus(PaneTarget),
    PaneCopyCwd(PaneTarget),
    PaneSelectModel(PaneTarget),
    PaneSelectEffort(PaneTarget),
    PaneSelectMode(PaneTarget),
    PaneEditCollab(PaneTarget),
    PaneToggleSplit(PaneTarget),
    PaneSwap(PaneTarget),
    PaneStop(PaneTarget),
    PaneClose(PaneTarget),
    PaneJumpParent(String),
    PaneToggleCard { pane: PaneTarget, item_idx: usize },
    PaneToggleDiffMode { pane: PaneTarget, item_idx: usize },
    PaneOpenChildSplit(String),
    PaneJumpChild(String),
    PaneStopChild(String),
    PaneCloseChild(String),
    PaneScrollBottom(PaneTarget),
    PaneQuickPrompt { pane: PaneTarget, text: String },
    PanePermSelect { request_id: String, option_id: String },
    PanePermCancel { request_id: String },
    PanePermToggleDetails(PaneTarget),
    PaneElicitField { pane: PaneTarget, field_idx: usize },
    PaneElicitOption { pane: PaneTarget, field_idx: usize, opt_val: String },
    PaneElicitAccept { pane: PaneTarget, tab_id: String },
    PaneElicitDecline { request_id: String },
    PaneElicitCancel { request_id: String },
    PaneElicitOpenUrl { url: String },
    PaneElicitCopyUrl { url: String },
    PaneComposer(PaneTarget),
    PaneSend(PaneTarget),
    PaneSlashSelect { pane: PaneTarget, idx: usize },

    DrawerToggle,
    DrawerFilter(LogFilter),
    DrawerAutoScroll,
    DrawerClear,
    DrawerToggleEntry(usize),

    ModalBackdrop,
    ModalCard,
    ModalNewTab(crate::tui::state::NewModalTab),
    ModalAgentRow(usize),
    ModalOpenDirPicker,
    ModalNewCollabToggle,
    ModalNewCollabMode,
    ModalNewCollabDepth,
    ModalNewCollabFanOut,
    ModalNewCollabSave,
    ModalNewSubmit,
    ModalSessionCollabToggle,
    ModalSessionCollabMode,
    ModalSessionCollabDepth,
    ModalSessionCollabFanOut,
    ModalSessionCollabIdle,
    ModalSessionCollabAgentToggle(String),
    ModalSessionCollabAgentReset,
    ModalSessionCollabSaveProject,
    ModalSessionCollabApply,
    ModalHistoryScope,
    ModalHistoryRestoreMode,
    ModalHistoryItem(usize),
    ModalHistoryDelete(usize),
    ModalHistoryLoadMore,
    ModalHistoryManualToggle,
    ModalDirParent,
    ModalDirShowHidden,
    ModalDirMkdirToggle,
    ModalDirPathEditToggle,
    ModalDirRoot(usize),
    ModalDirEntry(usize),
    ModalDirConfirm,
    ModalApprovalItem(usize),
    ModalApprovalOption { request_id: String, option_id: String },
    ModalApprovalPermCancel { request_id: String },
    ModalApprovalOpenSplit(String),
    ModalApprovalJumpPrimary(String),
    ModalApprovalElicitOpenUrl(String),
    ModalApprovalElicitCancel(String),
    ModalApprovalElicitDecline(String),
    ModalAgentConfigRow(usize),
    ModalAgentConfigNew,
    ModalAgentConfigAllowSubToggle,
    ModalAgentConfigTestQuota,
    ModalAgentConfigSave,
    ModalAgentConfigDelete,
    ModalQuotaRefreshAll,
    ModalQuotaRefreshAgent(String),
    ModalQuotaEditAgent(String),
    ModalQuotaRow(usize),
    ModalConfigOptionRow(usize),
    ModalCommandPaletteRow(usize),
    ModalClose,
}

#[derive(Debug, Clone)]
pub struct HitRegion {
    pub rect: Rect,
    pub target: HitTarget,
}

#[derive(Debug, Clone)]
pub struct SelectableRegion {
    pub pane: SelectablePane,
    pub rect: Rect,
}

#[derive(Debug, Clone)]
pub struct ScrollRegion {
    pub target: ScrollTarget,
    pub rect: Rect,
}

#[derive(Debug, Default)]
pub struct HitMap {
    pub hits: Vec<HitRegion>,
    pub selectables: Vec<SelectableRegion>,
    pub scrolls: Vec<ScrollRegion>,
}

impl HitMap {
    pub fn clear(&mut self) {
        self.hits.clear();
        self.selectables.clear();
        self.scrolls.clear();
    }

    pub fn push_hit(&mut self, rect: Rect, target: HitTarget) {
        if rect.width > 0 && rect.height > 0 {
            self.hits.push(HitRegion { rect, target });
        }
    }

    pub fn push_selectable(&mut self, rect: Rect, pane: SelectablePane) {
        if rect.width > 0 && rect.height > 0 {
            self.selectables.push(SelectableRegion { pane, rect });
        }
    }

    pub fn push_scroll(&mut self, rect: Rect, target: ScrollTarget) {
        if rect.width > 0 && rect.height > 0 {
            self.scrolls.push(ScrollRegion { target, rect });
        }
    }

    pub fn hit_test(&self, col: u16, row: u16) -> Option<&HitTarget> {
        self.hits
            .iter()
            .rev()
            .find(|r| r.rect.contains((col, row).into()))
            .map(|r| &r.target)
    }

    pub fn selectable_at(&self, col: u16, row: u16) -> Option<&SelectableRegion> {
        self.selectables
            .iter()
            .rev()
            .find(|r| r.rect.contains((col, row).into()))
    }

    pub fn scroll_at(&self, col: u16, row: u16) -> Option<ScrollTarget> {
        self.scrolls
            .iter()
            .rev()
            .find(|r| r.rect.contains((col, row).into()))
            .map(|r| r.target)
    }
}

#[derive(Debug, Clone)]
pub struct PaneSelection {
    pub pane: SelectablePane,
    pub bounds: Rect,
    pub anchor: (u16, u16),
    pub focus: (u16, u16),
    pub dragging: bool,
    pub moved: bool,
}

impl PaneSelection {
    pub fn new(pane: SelectablePane, bounds: Rect, col: u16, row: u16) -> Self {
        let clamped = clamp_point(bounds, col, row);
        Self {
            pane,
            bounds,
            anchor: clamped,
            focus: clamped,
            dragging: true,
            moved: false,
        }
    }

    pub fn update_focus(&mut self, col: u16, row: u16) {
        let clamped = clamp_point(self.bounds, col, row);
        if clamped != self.anchor {
            self.moved = true;
        }
        self.focus = clamped;
    }

    pub fn ordered_points(&self) -> ((u16, u16), (u16, u16)) {
        let a = clamp_point(self.bounds, self.anchor.0, self.anchor.1);
        let b = clamp_point(self.bounds, self.focus.0, self.focus.1);
        if (a.1, a.0) <= (b.1, b.0) {
            (a, b)
        } else {
            (b, a)
        }
    }
}

pub fn clamp_point(bounds: Rect, col: u16, row: u16) -> (u16, u16) {
    let max_x = bounds.right().saturating_sub(1).max(bounds.x);
    let max_y = bounds.bottom().saturating_sub(1).max(bounds.y);
    (col.clamp(bounds.x, max_x), row.clamp(bounds.y, max_y))
}

/// Highlight selected cells strictly inside `sel.bounds` and extract UTF-8 text.
/// Wide CJK characters properly skip their trailing spacer cell so copied text has
/// zero extra whitespace or cross-pane spillover.
pub fn apply_selection_and_extract(buf: &mut Buffer, sel: &PaneSelection, theme: &Theme) -> String {
    if !sel.moved || sel.bounds.width == 0 || sel.bounds.height == 0 {
        return String::new();
    }

    let bounds = sel.bounds.intersection(*buf.area());
    if bounds.width == 0 || bounds.height == 0 {
        return String::new();
    }

    let (start, end) = sel.ordered_points();
    let sel_style = Style::default().bg(theme.selection_bg).fg(theme.selection_fg);

    let mut lines_out = Vec::new();

    for y in start.1..=end.1 {
        if y < bounds.y || y >= bounds.bottom() {
            continue;
        }
        let x_start = if y == start.1 { start.0 } else { bounds.x }.max(bounds.x);
        let x_end = if y == end.1 {
            end.0
        } else {
            bounds.right().saturating_sub(1)
        }
        .min(bounds.right().saturating_sub(1));

        if x_start > x_end {
            continue;
        }

        let mut row_text = String::new();
        let mut x = x_start;
        while x <= x_end {
            if let Some(cell) = buf.cell_mut((x, y)) {
                cell.set_style(sel_style);
                let sym = cell.symbol().to_string();
                let w = UnicodeWidthStr::width(sym.as_str());
                row_text.push_str(&sym);
                if w > 1 {
                    for dx in 1..w as u16 {
                        if x + dx <= x_end
                            && let Some(cont) = buf.cell_mut((x + dx, y))
                        {
                            cont.set_style(sel_style);
                        }
                    }
                    x += w as u16;
                    continue;
                }
            }
            x += 1;
        }

        lines_out.push(row_text.trim_end().to_string());
    }

    lines_out.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tui::theme::{ColorProfile, ThemeMode};

    #[test]
    fn selection_strictly_clamps_to_single_pane_and_handles_cjk() {
        let theme = Theme::from_mode(ThemeMode::Dark, ColorProfile::Ansi256);
        let area = Rect::new(0, 0, 30, 5);
        let mut buf = Buffer::empty(area);
        buf.set_string(0, 1, "SIDEBAR|你好世界|RIGHT", Style::default());
        buf.set_string(0, 2, "SIDEBAR|hello   |RIGHT", Style::default());

        let primary_bounds = Rect::new(8, 1, 8, 2);
        let mut sel = PaneSelection::new(SelectablePane::PrimaryChat, primary_bounds, 8, 1);
        // Drag far outside primary_bounds into sidebar & right pane
        sel.update_focus(29, 4);

        assert_eq!(sel.focus, (15, 2));
        let extracted = apply_selection_and_extract(&mut buf, &sel, &theme);
        assert_eq!(extracted, "你好世界\nhello");
        // Verify sidebar cell at (2, 1) and right pane cell at (20, 1) were NOT highlighted
        assert_ne!(buf.cell((2, 1)).unwrap().bg, theme.selection_bg);
        assert_ne!(buf.cell((20, 1)).unwrap().bg, theme.selection_bg);
        assert_eq!(buf.cell((8, 1)).unwrap().bg, theme.selection_bg);
    }
}
