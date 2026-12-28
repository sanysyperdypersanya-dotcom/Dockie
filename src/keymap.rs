//! Converts winit keyboard events into the keyboard events Servo expects.

use keyboard_types::{Code, Key, KeyState, Location, Modifiers, NamedKey};
use servo::{InputEvent, KeyboardEvent as ServoKeyboardEvent};
use winit::event::{ElementState, KeyEvent};
use winit::keyboard::{
    Key as WinitKey, KeyCode, KeyLocation, ModifiersState, NamedKey as WinitNamedKey, PhysicalKey,
};

pub fn modifiers_from_winit(state: ModifiersState) -> Modifiers {
    let mut modifiers = Modifiers::empty();
    modifiers.set(Modifiers::CONTROL, state.control_key());
    modifiers.set(Modifiers::SHIFT, state.shift_key());
    modifiers.set(Modifiers::ALT, state.alt_key());
    modifiers.set(Modifiers::META, state.super_key());
    modifiers
}

fn key_from_winit(key: &WinitKey) -> Key {
    match key {
        WinitKey::Named(WinitNamedKey::Space) => Key::Character(" ".to_string()),
        WinitKey::Named(named) => {
            let name = format!("{named:?}");
            Key::Named(name.parse::<NamedKey>().unwrap_or(NamedKey::Unidentified))
        }
        WinitKey::Character(text) => Key::Character(text.to_string()),
        WinitKey::Unidentified(_) | WinitKey::Dead(_) => Key::Named(NamedKey::Unidentified),
    }
}

#[allow(deprecated)]
fn code_from_winit(code: KeyCode) -> Code {
    match code {
        // winit follows the W3C UI Events names for the Meta keys; keyboard-types
        // calls them MetaLeft/MetaRight and uses "Super" for the generic Meta key.
        KeyCode::SuperLeft => Code::MetaLeft,
        KeyCode::SuperRight => Code::MetaRight,
        KeyCode::Meta => Code::Super,
        other => format!("{other:?}").parse::<Code>().unwrap_or(Code::Unidentified),
    }
}

fn location_from_winit(location: KeyLocation) -> Location {
    match location {
        KeyLocation::Standard => Location::Standard,
        KeyLocation::Left => Location::Left,
        KeyLocation::Right => Location::Right,
        KeyLocation::Numpad => Location::Numpad,
    }
}

/// Builds the Servo input event for a winit key event (both press and release).
pub fn keyboard_event_from_winit(event: &KeyEvent, modifiers: ModifiersState) -> InputEvent {
    let state = match event.state {
        ElementState::Pressed => KeyState::Down,
        ElementState::Released => KeyState::Up,
    };
    let code = match event.physical_key {
        PhysicalKey::Code(code) => code_from_winit(code),
        PhysicalKey::Unidentified(_) => Code::Unidentified,
    };
    let keyboard_event = keyboard_types::KeyboardEvent {
        state,
        key: key_from_winit(&event.logical_key),
        code,
        location: location_from_winit(event.location),
        modifiers: modifiers_from_winit(modifiers),
        repeat: event.repeat,
        is_composing: false,
    };
    InputEvent::Keyboard(ServoKeyboardEvent::new(keyboard_event))
}
