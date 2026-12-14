//! Encodes keyboard input, pasted text, and mouse-wheel movement as the
//! bytes a terminal program expects (xterm conventions).

use crate::value_objects::terminal_screen::{
    CursorPosition, MouseEncoding, MouseReporting, MouseTracking,
};

/// A key pressed in a terminal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TerminalKey {
    /// Text typed by the user (one or more characters).
    Text(String),
    /// Return / Enter.
    Enter,
    /// Backspace.
    Backspace,
    /// Tab.
    Tab,
    /// Escape.
    Escape,
    /// Up arrow.
    Up,
    /// Down arrow.
    Down,
    /// Left arrow.
    Left,
    /// Right arrow.
    Right,
    /// Home.
    Home,
    /// End.
    End,
    /// Page Up.
    PageUp,
    /// Page Down.
    PageDown,
    /// Insert.
    Insert,
    /// Forward delete.
    Delete,
    /// Function key F1–F12 (other numbers produce no input).
    Function(u8),
}

/// Modifier keys held with a [`TerminalKey`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct KeyModifiers {
    /// Control (on macOS, the Control key, not Command).
    pub control: bool,
    /// Alt / Option.
    pub alt: bool,
    /// Shift.
    pub shift: bool,
}

impl KeyModifiers {
    /// xterm modifier parameter: 1 + shift + 2·alt + 4·control; `None` when
    /// no modifier is held.
    fn parameter(self) -> Option<u8> {
        let value = u8::from(self.shift) + 2 * u8::from(self.alt) + 4 * u8::from(self.control);
        (value > 0).then_some(value + 1)
    }
}

const ESC: u8 = 0x1b;

/// Bytes to send to the terminal program for `key` with `modifiers`.
///
/// `application_cursor` selects the arrow-key encoding requested by the
/// program (see `TerminalScreen::application_cursor`). Returns no bytes for
/// keys with no terminal meaning.
#[must_use]
pub fn encode_key(key: &TerminalKey, modifiers: KeyModifiers, application_cursor: bool) -> Vec<u8> {
    match key {
        TerminalKey::Text(text) => encode_text(text, modifiers),
        TerminalKey::Enter => alt_prefixed(b"\r", modifiers.alt),
        TerminalKey::Backspace => {
            // Ctrl+Backspace deletes a word in most shells (^H); plain is DEL.
            let byte = if modifiers.control { 0x08 } else { 0x7f };
            alt_prefixed(&[byte], modifiers.alt)
        }
        TerminalKey::Tab if modifiers.shift => b"\x1b[Z".to_vec(),
        TerminalKey::Tab => alt_prefixed(b"\t", modifiers.alt),
        TerminalKey::Escape => alt_prefixed(&[ESC], modifiers.alt),
        TerminalKey::Up => cursor_key(b'A', modifiers, application_cursor),
        TerminalKey::Down => cursor_key(b'B', modifiers, application_cursor),
        TerminalKey::Right => cursor_key(b'C', modifiers, application_cursor),
        TerminalKey::Left => cursor_key(b'D', modifiers, application_cursor),
        TerminalKey::Home => cursor_key(b'H', modifiers, application_cursor),
        TerminalKey::End => cursor_key(b'F', modifiers, application_cursor),
        TerminalKey::Insert => tilde_key(2, modifiers),
        TerminalKey::Delete => tilde_key(3, modifiers),
        TerminalKey::PageUp => tilde_key(5, modifiers),
        TerminalKey::PageDown => tilde_key(6, modifiers),
        TerminalKey::Function(number) => function_key(*number, modifiers),
    }
}

/// Bytes for pasting `text`: line breaks become carriage returns (as if
/// typed), and the text is wrapped in bracketed-paste markers when the
/// program asked for them (so it is not run line by line).
#[must_use]
pub fn encode_paste(text: &str, bracketed: bool) -> Vec<u8> {
    let normalized = text.replace("\r\n", "\r").replace('\n', "\r");
    if bracketed {
        // A pasted end marker would end the paste early; drop it.
        let safe = normalized.replace("\x1b[201~", "");
        let mut bytes = b"\x1b[200~".to_vec();
        bytes.extend_from_slice(safe.as_bytes());
        bytes.extend_from_slice(b"\x1b[201~");
        bytes
    } else {
        normalized.into_bytes()
    }
}

/// Which way the mouse wheel turned.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WheelDirection {
    /// Away from the user (content moves back, towards older lines).
    Up,
    /// Towards the user.
    Down,
}

/// A mouse button reported to terminal programs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MouseButton {
    /// The primary (usually left) button.
    Left,
    /// The middle button (or wheel click).
    Middle,
    /// The secondary (usually right) button.
    Right,
}

/// What the mouse did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MouseAction {
    /// A button was pressed.
    Press(MouseButton),
    /// A button was released.
    Release(MouseButton),
    /// The pointer moved to another cell, with this button held (`None`:
    /// no button).
    Move(Option<MouseButton>),
    /// The wheel turned one step.
    Wheel(WheelDirection),
}

/// A mouse event over the cell at `position`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MouseInput {
    /// What happened.
    pub action: MouseAction,
    /// Modifier keys held.
    pub modifiers: KeyModifiers,
    /// Cell under the pointer (0-based, on the visible grid).
    pub position: CursorPosition,
}

/// Bytes reporting `input` to a program that asked for mouse events with
/// `reporting`, or `None` when its tracking mode does not include this
/// kind of event (e.g. releases in X10 mode, or motion without
/// motion tracking).
///
/// Coordinates too large for the default encodings are clamped to the
/// largest they can carry.
#[must_use]
pub fn encode_mouse(input: MouseInput, reporting: MouseReporting) -> Option<Vec<u8>> {
    if !tracks(reporting.tracking, input.action) {
        return None;
    }
    let mut code = match input.action {
        MouseAction::Press(button) | MouseAction::Release(button) => button_code(button),
        MouseAction::Move(button) => 32 + button.map_or(3, button_code),
        MouseAction::Wheel(WheelDirection::Up) => 64,
        MouseAction::Wheel(WheelDirection::Down) => 65,
    };
    // X10 mode reports no modifiers.
    if reporting.tracking != MouseTracking::Press {
        let modifiers = input.modifiers;
        code += 4 * u32::from(modifiers.shift)
            + 8 * u32::from(modifiers.alt)
            + 16 * u32::from(modifiers.control);
    }
    let release = matches!(input.action, MouseAction::Release(_));
    // The protocol counts from 1.
    let column = u32::from(input.position.column) + 1;
    let row = u32::from(input.position.row) + 1;
    let bytes = match reporting.encoding {
        MouseEncoding::Sgr => {
            let end = if release { 'm' } else { 'M' };
            format!("\x1b[<{code};{column};{row}{end}").into_bytes()
        }
        MouseEncoding::Default | MouseEncoding::Utf8 => {
            // Releases do not say which button was released.
            if release {
                code = (code & !0b11) | 3;
            }
            let mut bytes = vec![ESC, b'[', b'M'];
            for value in [code, column, row] {
                push_coordinate(&mut bytes, 32 + value, reporting.encoding);
            }
            bytes
        }
    };
    Some(bytes)
}

/// Whether a program in `tracking` mode wants `action` reported.
fn tracks(tracking: MouseTracking, action: MouseAction) -> bool {
    match action {
        MouseAction::Press(_) | MouseAction::Wheel(_) => true,
        MouseAction::Release(_) => tracking != MouseTracking::Press,
        MouseAction::Move(Some(_)) => {
            matches!(
                tracking,
                MouseTracking::ButtonMotion | MouseTracking::AnyMotion
            )
        }
        MouseAction::Move(None) => tracking == MouseTracking::AnyMotion,
    }
}

fn button_code(button: MouseButton) -> u32 {
    match button {
        MouseButton::Left => 0,
        MouseButton::Middle => 1,
        MouseButton::Right => 2,
    }
}

/// Appends `value` as one byte (at most 255) or, in the UTF-8 encoding, as
/// one character (at most 2047, the largest of two UTF-8 bytes).
fn push_coordinate(bytes: &mut Vec<u8>, value: u32, encoding: MouseEncoding) {
    if encoding == MouseEncoding::Utf8 {
        let character = char::from_u32(value.min(2047)).unwrap_or(' ');
        let mut buffer = [0; 4];
        bytes.extend_from_slice(character.encode_utf8(&mut buffer).as_bytes());
    } else {
        bytes.push(u8::try_from(value.min(255)).unwrap_or(u8::MAX));
    }
}

fn encode_text(text: &str, modifiers: KeyModifiers) -> Vec<u8> {
    let mut chars = text.chars();
    if let (Some(single), None, true) = (chars.next(), chars.next(), modifiers.control)
        && let Some(byte) = control_byte(single)
    {
        return alt_prefixed(&[byte], modifiers.alt);
    }
    alt_prefixed(text.as_bytes(), modifiers.alt)
}

/// The control character typed by Ctrl + `key`, if there is one.
fn control_byte(key: char) -> Option<u8> {
    match key {
        // Already a control character (some platforms report it that way).
        '\u{0}'..='\u{1f}' => u8::try_from(key).ok(),
        'a'..='z' | 'A'..='Z' => u8::try_from(key.to_ascii_lowercase())
            .ok()
            .map(|b| b - b'a' + 1),
        ' ' | '@' | '2' => Some(0x00),
        '[' | '3' => Some(0x1b),
        '\\' | '4' => Some(0x1c),
        ']' | '5' => Some(0x1d),
        '^' | '6' => Some(0x1e),
        '_' | '-' | '7' => Some(0x1f),
        '?' | '8' => Some(0x7f),
        _ => None,
    }
}

fn alt_prefixed(bytes: &[u8], alt: bool) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len() + 1);
    if alt {
        out.push(ESC);
    }
    out.extend_from_slice(bytes);
    out
}

/// Arrows, Home, and End: `ESC [ X` (or `ESC O X` in application mode), or
/// `ESC [ 1 ; m X` with modifiers.
fn cursor_key(letter: u8, modifiers: KeyModifiers, application_cursor: bool) -> Vec<u8> {
    match modifiers.parameter() {
        Some(parameter) => format!("\x1b[1;{parameter}{}", char::from(letter)).into_bytes(),
        None if application_cursor => vec![ESC, b'O', letter],
        None => vec![ESC, b'[', letter],
    }
}

/// Editing keys: `ESC [ n ~`, or `ESC [ n ; m ~` with modifiers.
fn tilde_key(number: u8, modifiers: KeyModifiers) -> Vec<u8> {
    match modifiers.parameter() {
        Some(parameter) => format!("\x1b[{number};{parameter}~").into_bytes(),
        None => format!("\x1b[{number}~").into_bytes(),
    }
}

fn function_key(number: u8, modifiers: KeyModifiers) -> Vec<u8> {
    let parameter = modifiers.parameter();
    match number {
        1..=4 => {
            let letter = char::from(b'P' + (number - 1));
            match parameter {
                Some(parameter) => format!("\x1b[1;{parameter}{letter}").into_bytes(),
                None => format!("\x1bO{letter}").into_bytes(),
            }
        }
        5..=12 => {
            let code = [15, 17, 18, 19, 20, 21, 23, 24][usize::from(number - 5)];
            tilde_key(code, modifiers)
        }
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NONE: KeyModifiers = KeyModifiers {
        control: false,
        alt: false,
        shift: false,
    };
    const CTRL: KeyModifiers = KeyModifiers {
        control: true,
        alt: false,
        shift: false,
    };
    const ALT: KeyModifiers = KeyModifiers {
        control: false,
        alt: true,
        shift: false,
    };
    const SHIFT: KeyModifiers = KeyModifiers {
        control: false,
        alt: false,
        shift: true,
    };

    fn key(key: TerminalKey, modifiers: KeyModifiers) -> Vec<u8> {
        encode_key(&key, modifiers, false)
    }

    fn text(value: &str) -> TerminalKey {
        TerminalKey::Text(value.to_owned())
    }

    const CELL: CursorPosition = CursorPosition { row: 4, column: 9 };

    fn reporting(tracking: MouseTracking, encoding: MouseEncoding) -> MouseReporting {
        MouseReporting { tracking, encoding }
    }

    fn mouse(
        action: MouseAction,
        modifiers: KeyModifiers,
        reporting: MouseReporting,
    ) -> Option<Vec<u8>> {
        encode_mouse(
            MouseInput {
                action,
                modifiers,
                position: CELL,
            },
            reporting,
        )
    }

    const SGR: MouseReporting = MouseReporting {
        tracking: MouseTracking::AnyMotion,
        encoding: MouseEncoding::Sgr,
    };

    #[test]
    fn wheel_is_reported_as_buttons_64_and_65_in_sgr() {
        let up = mouse(MouseAction::Wheel(WheelDirection::Up), NONE, SGR);
        assert_eq!(up.unwrap(), b"\x1b[<64;10;5M");
        let down = mouse(MouseAction::Wheel(WheelDirection::Down), NONE, SGR);
        assert_eq!(down.unwrap(), b"\x1b[<65;10;5M");
    }

    #[test]
    fn sgr_reports_presses_releases_and_motion_with_modifiers() {
        let press = mouse(MouseAction::Press(MouseButton::Left), NONE, SGR);
        assert_eq!(press.unwrap(), b"\x1b[<0;10;5M");
        let release = mouse(MouseAction::Release(MouseButton::Right), NONE, SGR);
        assert_eq!(release.unwrap(), b"\x1b[<2;10;5m");
        let drag = mouse(MouseAction::Move(Some(MouseButton::Middle)), NONE, SGR);
        assert_eq!(drag.unwrap(), b"\x1b[<33;10;5M");
        let hover = mouse(MouseAction::Move(None), NONE, SGR);
        assert_eq!(hover.unwrap(), b"\x1b[<35;10;5M");
        let all = KeyModifiers {
            control: true,
            alt: true,
            shift: true,
        };
        let modified = mouse(MouseAction::Press(MouseButton::Left), all, SGR);
        assert_eq!(modified.unwrap(), b"\x1b[<28;10;5M");
    }

    #[test]
    fn default_encoding_reports_releases_as_button_3() {
        let normal = reporting(MouseTracking::PressRelease, MouseEncoding::Default);
        let press = mouse(MouseAction::Press(MouseButton::Right), SHIFT, normal);
        assert_eq!(
            press.unwrap(),
            [0x1b, b'[', b'M', 32 + 2 + 4, 32 + 10, 32 + 5]
        );
        let release = mouse(MouseAction::Release(MouseButton::Right), SHIFT, normal);
        assert_eq!(
            release.unwrap(),
            [0x1b, b'[', b'M', 32 + 3 + 4, 32 + 10, 32 + 5]
        );
    }

    #[test]
    fn tracking_modes_filter_events() {
        let x10 = reporting(MouseTracking::Press, MouseEncoding::Sgr);
        assert_eq!(
            mouse(MouseAction::Press(MouseButton::Left), CTRL, x10).unwrap(),
            b"\x1b[<0;10;5M",
            "X10 mode reports no modifiers"
        );
        assert!(mouse(MouseAction::Wheel(WheelDirection::Up), NONE, x10).is_some());
        assert!(mouse(MouseAction::Release(MouseButton::Left), NONE, x10).is_none());

        let normal = reporting(MouseTracking::PressRelease, MouseEncoding::Sgr);
        assert!(mouse(MouseAction::Release(MouseButton::Left), NONE, normal).is_some());
        let drag = MouseAction::Move(Some(MouseButton::Left));
        assert!(mouse(drag, NONE, normal).is_none());

        let buttons = reporting(MouseTracking::ButtonMotion, MouseEncoding::Sgr);
        assert!(mouse(drag, NONE, buttons).is_some());
        assert!(mouse(MouseAction::Move(None), NONE, buttons).is_none());
        assert!(mouse(MouseAction::Move(None), NONE, SGR).is_some());
    }

    #[test]
    fn wheel_in_the_default_encoding_uses_offset_bytes() {
        let normal = reporting(MouseTracking::PressRelease, MouseEncoding::Default);
        let up = mouse(MouseAction::Wheel(WheelDirection::Up), NONE, normal);
        assert_eq!(up.unwrap(), [0x1b, b'[', b'M', 32 + 64, 32 + 10, 32 + 5]);
        let far = MouseInput {
            action: MouseAction::Wheel(WheelDirection::Down),
            modifiers: NONE,
            position: CursorPosition {
                row: 0,
                column: 400,
            },
        };
        let clamped = encode_mouse(far, normal).unwrap();
        assert_eq!(clamped, [0x1b, b'[', b'M', 32 + 65, 255, 33]);
    }

    #[test]
    fn utf8_encoding_writes_large_coordinates_as_characters() {
        let utf8 = reporting(MouseTracking::PressRelease, MouseEncoding::Utf8);
        let small = mouse(MouseAction::Wheel(WheelDirection::Up), NONE, utf8);
        assert_eq!(small.unwrap(), [0x1b, b'[', b'M', 32 + 64, 32 + 10, 32 + 5]);
        let at = |column| MouseInput {
            action: MouseAction::Wheel(WheelDirection::Up),
            modifiers: NONE,
            position: CursorPosition { row: 0, column },
        };
        let large = encode_mouse(at(299), utf8).unwrap();
        let mut expected = vec![0x1b, b'[', b'M', 32 + 64];
        expected.extend_from_slice("\u{14c}".as_bytes()); // 32 + 300
        expected.push(33);
        assert_eq!(large, expected);
        let clamped = encode_mouse(at(u16::MAX), utf8).unwrap();
        assert!(clamped.ends_with(&[0xdf, 0xbf, 33]), "{clamped:?}");
    }

    #[test]
    fn text_is_sent_as_utf8() {
        assert_eq!(key(text("a"), NONE), b"a");
        assert_eq!(key(text("é"), NONE), "é".as_bytes());
        assert_eq!(key(text("A"), SHIFT), b"A");
    }

    #[test]
    fn control_letters_become_control_characters() {
        assert_eq!(key(text("c"), CTRL), [0x03]);
        assert_eq!(key(text("C"), CTRL), [0x03]);
        assert_eq!(key(text("a"), CTRL), [0x01]);
        assert_eq!(key(text("z"), CTRL), [0x1a]);
        assert_eq!(key(text("\u{3}"), CTRL), [0x03]);
        assert_eq!(key(text(" "), CTRL), [0x00]);
        assert_eq!(key(text("["), CTRL), [0x1b]);
        assert_eq!(key(text("\\"), CTRL), [0x1c]);
        assert_eq!(key(text("]"), CTRL), [0x1d]);
        assert_eq!(key(text("^"), CTRL), [0x1e]);
        assert_eq!(key(text("_"), CTRL), [0x1f]);
        assert_eq!(key(text("?"), CTRL), [0x7f]);
    }

    #[test]
    fn control_with_unmapped_or_long_text_sends_the_text() {
        assert_eq!(key(text("é"), CTRL), "é".as_bytes());
        assert_eq!(key(text("ab"), CTRL), b"ab");
    }

    #[test]
    fn alt_prefixes_escape() {
        assert_eq!(key(text("b"), ALT), b"\x1bb");
        let both = KeyModifiers {
            control: true,
            alt: true,
            shift: false,
        };
        assert_eq!(key(text("c"), both), b"\x1b\x03");
        assert_eq!(key(TerminalKey::Enter, ALT), b"\x1b\r");
        assert_eq!(key(TerminalKey::Escape, ALT), b"\x1b\x1b");
    }

    #[test]
    fn editing_keys() {
        assert_eq!(key(TerminalKey::Enter, NONE), b"\r");
        assert_eq!(key(TerminalKey::Backspace, NONE), [0x7f]);
        assert_eq!(key(TerminalKey::Backspace, CTRL), [0x08]);
        assert_eq!(key(TerminalKey::Tab, NONE), b"\t");
        assert_eq!(key(TerminalKey::Tab, SHIFT), b"\x1b[Z");
        assert_eq!(key(TerminalKey::Escape, NONE), b"\x1b");
        assert_eq!(key(TerminalKey::Insert, NONE), b"\x1b[2~");
        assert_eq!(key(TerminalKey::Delete, NONE), b"\x1b[3~");
        assert_eq!(key(TerminalKey::PageUp, NONE), b"\x1b[5~");
        assert_eq!(key(TerminalKey::PageDown, SHIFT), b"\x1b[6;2~");
    }

    #[test]
    fn arrows_follow_cursor_mode_and_modifiers() {
        assert_eq!(key(TerminalKey::Up, NONE), b"\x1b[A");
        assert_eq!(key(TerminalKey::Down, NONE), b"\x1b[B");
        assert_eq!(key(TerminalKey::Right, NONE), b"\x1b[C");
        assert_eq!(key(TerminalKey::Left, NONE), b"\x1b[D");
        assert_eq!(key(TerminalKey::Home, NONE), b"\x1b[H");
        assert_eq!(key(TerminalKey::End, NONE), b"\x1b[F");
        assert_eq!(encode_key(&TerminalKey::Up, NONE, true), b"\x1bOA");
        assert_eq!(encode_key(&TerminalKey::Left, ALT, true), b"\x1b[1;3D");
        assert_eq!(key(TerminalKey::Right, CTRL), b"\x1b[1;5C");
        assert_eq!(key(TerminalKey::Up, SHIFT), b"\x1b[1;2A");
    }

    #[test]
    fn function_keys() {
        assert_eq!(key(TerminalKey::Function(1), NONE), b"\x1bOP");
        assert_eq!(key(TerminalKey::Function(4), NONE), b"\x1bOS");
        assert_eq!(key(TerminalKey::Function(2), SHIFT), b"\x1b[1;2Q");
        assert_eq!(key(TerminalKey::Function(5), NONE), b"\x1b[15~");
        assert_eq!(key(TerminalKey::Function(10), NONE), b"\x1b[21~");
        assert_eq!(key(TerminalKey::Function(12), CTRL), b"\x1b[24;5~");
        assert!(key(TerminalKey::Function(0), NONE).is_empty());
        assert!(key(TerminalKey::Function(13), NONE).is_empty());
    }

    #[test]
    fn paste_converts_line_breaks() {
        assert_eq!(encode_paste("a\nb\r\nc", false), b"a\rb\rc");
    }

    #[test]
    fn bracketed_paste_wraps_text_and_strips_end_markers() {
        assert_eq!(encode_paste("ls\n", true), b"\x1b[200~ls\r\x1b[201~");
        assert_eq!(encode_paste("x\x1b[201~y", true), b"\x1b[200~xy\x1b[201~");
    }
}
