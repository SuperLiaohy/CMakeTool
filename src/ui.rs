//! 交互控件：树形层级导航的列表小部件。
//! dialoguer 的多选/单选控件不支持自定义左右键，这里基于 crossterm 自建：
//! - `select_one`：单选列表（依赖类别层）。↑↓ 移动，→/Enter 进入；顶层 ← 无动作
//! - `multi_select`：多选列表（包层）。Space 勾选，→ 配置当前项，← 请求返回，Enter 确认
//! - `info_screen`：信息屏（如 custom 包规则摘要），任意键返回
//!
//! 绘制策略与 dialoguer 一致：在主屏当前位置原位重绘，控件退出时清除临时列表，
//! 只留下“提示: 结果”。行内容按终端宽度截断（中文按 2 列算），并按终端高度
//! 分页，避免折行、滚屏导致光标错位与上一帧残留。

use crossterm::{
    cursor,
    event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers},
    execute, queue,
    style::Print,
    terminal::{self, Clear, ClearType},
};
use std::cell::Cell;
use std::io::{self, Write};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

struct RawTerm {
    /// 当前帧占用的行数；Drop 时据此清掉临时控件。
    frame_lines: Cell<u16>,
}

impl RawTerm {
    fn enter() -> io::Result<RawTerm> {
        terminal::enable_raw_mode()?;
        execute!(io::stdout(), cursor::Hide)?;
        Ok(RawTerm {
            frame_lines: Cell::new(0),
        })
    }
}

impl Drop for RawTerm {
    fn drop(&mut self) {
        let lines = self.frame_lines.get();
        let mut out = io::stdout();
        if lines > 0 {
            let _ = execute!(
                out,
                cursor::MoveUp(lines),
                cursor::MoveToColumn(0),
                Clear(ClearType::FromCursorDown)
            );
        }
        let _ = execute!(out, cursor::Show);
        let _ = terminal::disable_raw_mode();
    }
}

/// 终端尺寸，宽或高取不到、为 0 时分别回退 80、24。
fn term_size() -> (u16, u16) {
    terminal::size()
        .map(|(w, h)| (if w == 0 { 80 } else { w }, if h == 0 { 24 } else { h }))
        .unwrap_or((80, 24))
}

/// 当前页的 [start, end) 与页码。每页给标题预留一行。
fn page_range(len: usize, cur: usize, rows: u16) -> (usize, usize, usize, usize) {
    let page_len = usize::from(rows.saturating_sub(1).max(1));
    let pages = len.div_ceil(page_len).max(1);
    let page = (cur / page_len).min(pages - 1);
    let start = page * page_len;
    (start, (start + page_len).min(len), page + 1, pages)
}

fn prompt_line(prompt: &str, page: usize, pages: usize) -> String {
    if pages > 1 {
        format!("{prompt}: [Page {page}/{pages}]")
    } else {
        format!("{prompt}:")
    }
}

/// 清除临时列表后，像 dialoguer 一样把最终选择留在主屏历史中。
fn finish_selection(raw: RawTerm, prompt: &str, selection: &str) -> io::Result<()> {
    drop(raw);
    let mut out = io::stdout();
    writeln!(out, "{prompt}: {selection}")?;
    out.flush()
}

/// 按显示宽度截断到 max_width 列（中文按 2 列），超出加省略号。
fn truncate_display(s: &str, max_width: u16) -> String {
    let max_width = usize::from(max_width.max(1));
    let mut width = 0;
    let mut out = String::new();
    for ch in s.chars() {
        let w = UnicodeWidthChar::width(ch).unwrap_or(0);
        if width + w > max_width {
            break;
        }
        width += w;
        out.push(ch);
    }
    if out.width() < s.width() {
        out.push('…');
    }
    out
}

/// 在主屏当前位置整帧重绘。
/// 注意 raw 模式下终端不做 NL→CRNL 转换，必须用 \r\n，
/// 否则每行会从上一行的列尾开始，出现逐行累积缩进。
fn paint(raw: &RawTerm, lines: &[String]) -> io::Result<()> {
    let mut out = io::stdout();
    let previous_lines = raw.frame_lines.get();
    if previous_lines > 0 {
        execute!(
            out,
            cursor::MoveUp(previous_lines),
            cursor::MoveToColumn(0),
            Clear(ClearType::FromCursorDown)
        )?;
    }
    for l in lines {
        queue!(out, Print(l), Print("\r\n"))?;
    }
    out.flush()?;
    raw.frame_lines
        .set(lines.len().try_into().unwrap_or(u16::MAX));
    Ok(())
}

/// 读取一次按键（忽略 Release 事件；Ctrl-C 归一为 Esc）。
fn read_key() -> io::Result<Option<KeyCode>> {
    loop {
        match event::read()? {
            Event::Key(KeyEvent {
                code,
                kind,
                modifiers,
                ..
            }) => {
                if kind == KeyEventKind::Release {
                    continue;
                }
                if modifiers.contains(KeyModifiers::CONTROL) && code == KeyCode::Char('c') {
                    return Ok(Some(KeyCode::Esc));
                }
                return Ok(Some(code));
            }
            _ => continue,
        }
    }
}

/// 顶层单选列表。返回 Some(选中索引) 表示进入；← 无动作，Esc/Ctrl-C 返回 None。
pub fn select_one(prompt: &str, items: &[String], default: usize) -> io::Result<Option<usize>> {
    let raw = RawTerm::enter()?;
    if items.is_empty() {
        return Ok(None);
    }
    let mut cur = default.min(items.len() - 1);
    loop {
        let (cols, rows) = term_size();
        let (start, end, page, pages) = page_range(items.len(), cur, rows);
        let title = format!("{prompt}（↑↓ 移动，→/Enter 进入）");
        let mut lines = vec![truncate_display(&prompt_line(&title, page, pages), cols)];
        for (i, it) in items.iter().enumerate().take(end).skip(start) {
            let arrow = if i == cur { ">" } else { " " };
            lines.push(truncate_display(&format!("{arrow} {it}"), cols));
        }
        paint(&raw, &lines)?;
        match read_key()? {
            Some(KeyCode::Up) => cur = cur.saturating_sub(1),
            Some(KeyCode::Down) => cur = (cur + 1).min(items.len() - 1),
            Some(KeyCode::Enter | KeyCode::Right) => {
                finish_selection(raw, prompt, &items[cur])?;
                return Ok(Some(cur));
            }
            Some(KeyCode::Left) => {}
            Some(KeyCode::Esc) | None => return Ok(None),
            _ => {}
        }
    }
}

/// 多选列表的动作结果。
pub enum ListAction {
    /// Enter：确认当前勾选
    Confirm,
    /// ←：请求返回上层，由调用方决定保存或放弃变化
    Back,
    /// Esc/Ctrl-C：取消并放弃当前层变化
    Cancel,
    /// →：进入当前项的配置
    Configure(usize),
}

/// 多选列表。states 传入/传出勾选状态，cur 传入/传出光标位置（配置返回后保持原位）。
pub fn multi_select(
    prompt: &str,
    items: &[String],
    states: &mut [bool],
    cur: &mut usize,
) -> io::Result<ListAction> {
    let raw = RawTerm::enter()?;
    if items.is_empty() {
        return Ok(ListAction::Back);
    }
    *cur = (*cur).min(items.len() - 1);
    loop {
        let (cols, rows) = term_size();
        let (start, end, page, pages) = page_range(items.len(), *cur, rows);
        let title = format!("{prompt}（↑↓ 移动，Space 勾选，→ 配置，← 返回，Enter 确认）");
        let mut lines = vec![truncate_display(&prompt_line(&title, page, pages), cols)];
        for (i, it) in items.iter().enumerate().take(end).skip(start) {
            let mark = if states[i] { "x" } else { " " };
            let arrow = if i == *cur { ">" } else { " " };
            lines.push(truncate_display(&format!("{arrow} [{mark}] {it}"), cols));
        }
        paint(&raw, &lines)?;
        match read_key()? {
            Some(KeyCode::Up) => *cur = cur.saturating_sub(1),
            Some(KeyCode::Down) => *cur = (*cur + 1).min(items.len() - 1),
            Some(KeyCode::Char(' ')) => states[*cur] = !states[*cur],
            Some(KeyCode::Enter) => {
                let selection = items
                    .iter()
                    .zip(states.iter())
                    .filter(|(_, selected)| **selected)
                    .map(|(item, _)| item.as_str())
                    .collect::<Vec<_>>()
                    .join(", ");
                finish_selection(raw, prompt, &selection)?;
                return Ok(ListAction::Confirm);
            }
            Some(KeyCode::Right) => return Ok(ListAction::Configure(*cur)),
            Some(KeyCode::Left) => return Ok(ListAction::Back),
            Some(KeyCode::Esc) | None => return Ok(ListAction::Cancel),
            _ => {}
        }
    }
}

/// 信息屏（只读展示，任意键返回）。
pub fn info_screen(title: &str, lines: &[String]) -> io::Result<()> {
    let raw = RawTerm::enter()?;
    let (cols, _) = term_size();
    let mut frame = vec![truncate_display(&format!("{title}（任意键返回）:"), cols)];
    frame.extend(lines.iter().map(|l| truncate_display(l, cols)));
    paint(&raw, &frame)?;
    let _ = read_key()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn page_range_keeps_cursor_on_visible_page() {
        assert_eq!(page_range(30, 0, 10), (0, 9, 1, 4));
        assert_eq!(page_range(30, 9, 10), (9, 18, 2, 4));
        assert_eq!(page_range(30, 29, 10), (27, 30, 4, 4));
    }

    #[test]
    fn prompt_page_style_matches_dialoguer() {
        assert_eq!(prompt_line("选择依赖", 1, 1), "选择依赖:");
        assert_eq!(prompt_line("选择依赖", 2, 3), "选择依赖: [Page 2/3]");
    }
}
