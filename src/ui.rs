//! 交互控件：树形层级导航的列表小部件。
//! dialoguer 的多选/单选控件不支持自定义左右键，这里基于 crossterm 自建：
//! - `select_one`：单选列表（依赖类别层）。↑↓ 移动，→/Enter 进入，← 返回（顶层 = 完成）
//! - `multi_select`：多选列表（包层）。Space 勾选，→ 配置当前项，← 返回（放弃本次勾选），Enter 确认
//! - `info_screen`：信息屏（如 custom 包规则摘要），任意键返回
//!
//! 绘制策略：在备用屏幕（alternate screen）内绘制，每次整帧从 (0,0) 重绘，
//! 行内容按终端宽度截断（中文按 2 列算），避免折行导致光标错位与上一帧残留；
//! 控件退出即离开备用屏幕，主屏上的 dialoguer 提示不会被污染。
//! dialoguer 的 Confirm/Input 在控件外（主屏）照常使用。

use crossterm::{
    cursor,
    event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers},
    execute, queue,
    style::Print,
    terminal::{self, Clear, ClearType},
};
use std::io::{self, Write};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

struct RawTerm;

impl RawTerm {
    fn enter() -> io::Result<RawTerm> {
        terminal::enable_raw_mode()?;
        execute!(
            io::stdout(),
            terminal::EnterAlternateScreen,
            cursor::Hide,
            Clear(ClearType::All),
            cursor::MoveTo(0, 0)
        )?;
        Ok(RawTerm)
    }
}

impl Drop for RawTerm {
    fn drop(&mut self) {
        let _ = execute!(io::stdout(), cursor::Show, terminal::LeaveAlternateScreen);
        let _ = terminal::disable_raw_mode();
    }
}

/// 终端宽度（列数），取不到或为 0 时回退 80。
fn term_cols() -> u16 {
    terminal::size()
        .map(|(w, _)| if w == 0 { 80 } else { w })
        .unwrap_or(80)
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

/// 整帧重绘：从 (0,0) 开始清屏再逐行输出。
/// 注意 raw 模式下终端不做 NL→CRNL 转换，必须用 \r\n，
/// 否则每行会从上一行的列尾开始，出现逐行累积缩进。
fn paint(lines: &[String]) -> io::Result<()> {
    let mut out = io::stdout();
    execute!(out, cursor::MoveTo(0, 0), Clear(ClearType::FromCursorDown))?;
    for l in lines {
        queue!(out, Print(l), Print("\r\n"))?;
    }
    out.flush()?;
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

/// 单选列表。返回 Some(选中索引) 表示进入；None 表示返回上层（顶层即完成）。
pub fn select_one(prompt: &str, items: &[String], default: usize) -> io::Result<Option<usize>> {
    let _raw = RawTerm::enter()?;
    if items.is_empty() {
        return Ok(None);
    }
    let cols = term_cols();
    let mut cur = default.min(items.len() - 1);
    loop {
        let mut lines = vec![truncate_display(
            &format!("{prompt}（↑↓ 移动，→/Enter 进入，← 返回）:"),
            cols,
        )];
        for (i, it) in items.iter().enumerate() {
            let arrow = if i == cur { ">" } else { " " };
            lines.push(truncate_display(&format!("{arrow} {it}"), cols));
        }
        paint(&lines)?;
        match read_key()? {
            Some(KeyCode::Up) => cur = cur.saturating_sub(1),
            Some(KeyCode::Down) => cur = (cur + 1).min(items.len() - 1),
            Some(KeyCode::Enter | KeyCode::Right) => return Ok(Some(cur)),
            Some(KeyCode::Left | KeyCode::Esc) | None => return Ok(None),
            _ => {}
        }
    }
}

/// 多选列表的动作结果。
pub enum ListAction {
    /// Enter：确认当前勾选
    Confirm,
    /// ←/Esc：返回上层（勾选不生效）
    Back,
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
    let _raw = RawTerm::enter()?;
    if items.is_empty() {
        return Ok(ListAction::Back);
    }
    let cols = term_cols();
    *cur = (*cur).min(items.len() - 1);
    loop {
        let mut lines = vec![truncate_display(
            &format!("{prompt}（↑↓ 移动，Space 勾选，→ 配置，← 返回，Enter 确认）:"),
            cols,
        )];
        for (i, it) in items.iter().enumerate() {
            let mark = if states[i] { "x" } else { " " };
            let arrow = if i == *cur { ">" } else { " " };
            lines.push(truncate_display(&format!("{arrow} [{mark}] {it}"), cols));
        }
        paint(&lines)?;
        match read_key()? {
            Some(KeyCode::Up) => *cur = cur.saturating_sub(1),
            Some(KeyCode::Down) => *cur = (*cur + 1).min(items.len() - 1),
            Some(KeyCode::Char(' ')) => states[*cur] = !states[*cur],
            Some(KeyCode::Enter) => return Ok(ListAction::Confirm),
            Some(KeyCode::Right) => return Ok(ListAction::Configure(*cur)),
            Some(KeyCode::Left | KeyCode::Esc) | None => return Ok(ListAction::Back),
            _ => {}
        }
    }
}

/// 信息屏（只读展示，任意键返回）。
pub fn info_screen(title: &str, lines: &[String]) -> io::Result<()> {
    let _raw = RawTerm::enter()?;
    let cols = term_cols();
    let mut frame = vec![truncate_display(&format!("{title}（任意键返回）:"), cols)];
    frame.extend(lines.iter().map(|l| truncate_display(l, cols)));
    paint(&frame)?;
    let _ = read_key()?;
    Ok(())
}
